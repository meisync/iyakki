//! Types moved out of `iyakki_agent::gitjobs` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.

use std::path::{PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GitCheck {
    Ready { path: PathBuf, version: String },
    Missing { message: String },
}

/// `@gitea-iyakki-gitea/team/app` (or `gitea:gitea-iyakki-gitea/team/app`): a repository of a git service of the platform services
/// (`docs/PLATFORM-SERVICES.md`) named by its instance, resolved to its clone address.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InstanceRef {
    pub instance: String,
    /// The clone address (`https://host/team/app.git`; the service's own web address with the path added).
    pub url: String,
    pub host: String,
    /// The vault entry holding IYAKKI's token for that service, when it has one.
    pub token_vault: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CloneSpec {
    pub url: String,
    pub branch: String,
    pub depth: u32,
    /// The folder name the person chose; empty: from the address.
    pub folder: String,
    /// Also clone the repository's submodules (`--recurse-submodules`; `--shallow-submodules` when `depth` is set). Off unless the
    /// person asked: a submodule is another address the clone reaches, so it is only fetched over the transports of
    /// [`submodule_protocols`].
    pub submodules: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Op {
    Clone,
    Fetch,
    Pull,
    /// Send the branch of the repository to its `origin` (the workspace's own repository, after the review).
    Push,
}

impl Op {
    pub fn verb(self) -> &'static str {
        match self {
            Op::Clone => "clone",
            Op::Fetch => "fetch",
            Op::Pull => "pull",
            Op::Push => "push",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ItemState {
    Queued,
    Running,
    Done,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    Probing,
    Confirm,
    Running,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RepoStatus {
    pub branch: String,
    pub detached: bool,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    /// An upstream is named but git gave no ahead/behind line: the remote-tracking branch is not known in this clone (a shallow single-branch clone
    /// of another branch, a branch that was removed). Not "0 ahead, 0 behind" (F-SDK-7406, KI-3904). Remove with its test.
    #[serde(default)]
    pub upstream_gone: bool,
    pub changed: u32,
    pub untracked: u32,
    pub conflicted: u32,
}

impl RepoStatus {
    pub fn dirty(&self) -> bool {
        self.changed + self.untracked + self.conflicted > 0
    }
    /// `main ↑1 ↓2 ✎3`.
    pub fn summary(&self) -> String {
        let mut s = if self.detached { "detached".to_string() } else if self.branch.is_empty() { "no commits".to_string() } else { self.branch.clone() };
        if self.ahead > 0 {
            s.push_str(&format!(" ↑{}", self.ahead));
        }
        if self.behind > 0 {
            s.push_str(&format!(" ↓{}", self.behind));
        }
        if self.changed + self.conflicted > 0 {
            s.push_str(&format!(" ✎{}", self.changed + self.conflicted));
        }
        if self.untracked > 0 {
            s.push_str(&format!(" +{}", self.untracked));
        }
        s
    }
}

pub fn missing_message() -> String {
    if std::path::Path::new("/etc/iyakki-release").exists() {
        "git is not installed on this IYAKKI image. The web and Mac images include it; the libre image leaves out GPL programs that are not needed to boot, and no in-system install route exists for git yet. Use an image with git, or work with the files without cloning.".to_string()
    } else {
        "git is not installed on this computer. Install it with your system's package manager (Debian/Ubuntu `sudo apt install git`, Fedora `sudo dnf install git`, Arch `sudo pacman -S git`, macOS `xcode-select --install`, Windows https://git-scm.com); IYAKKI never runs sudo for you.".to_string()
    }
}

/// Reads `git status --porcelain=v2 --branch`.
pub fn parse_status(out: &str) -> RepoStatus {
    let mut s = RepoStatus::default();
    let mut saw_ab = false;
    for l in out.lines() {
        if let Some(r) = l.strip_prefix("# branch.head ") {
            if r == "(detached)" {
                s.detached = true;
            } else {
                s.branch = r.to_string();
            }
        } else if let Some(r) = l.strip_prefix("# branch.upstream ") {
            s.upstream = r.to_string();
        } else if let Some(r) = l.strip_prefix("# branch.ab ") {
            saw_ab = true;
            let mut it = r.split_whitespace();
            s.ahead = it.next().and_then(|x| x.trim_start_matches('+').parse().ok()).unwrap_or(0);
            s.behind = it.next().and_then(|x| x.trim_start_matches('-').parse().ok()).unwrap_or(0);
        } else if l.starts_with("1 ") || l.starts_with("2 ") {
            s.changed += 1;
        } else if l.starts_with("u ") {
            s.conflicted += 1;
        } else if l.starts_with("? ") {
            s.untracked += 1;
        }
    }
    s.upstream_gone = !s.upstream.is_empty() && !saw_ab;
    s
}

// ---- the data of a batch of git jobs (moved from iyakki_agent::gitjobs; the engine stays there)

use std::sync::Arc;

use crate::gitsite::RepoUrl;
use crate::hostkey::HostKey;
use crate::keys::Auth;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tools {
    pub git: PathBuf,
    /// Needed only for SSH addresses; the reason it is missing is kept for the message.
    pub ssh: Result<PathBuf, String>,
    /// Tests may clone from local paths.
    pub allow_local: bool,
}



pub type Probe = Arc<dyn Fn(&str, u16) -> Result<Vec<HostKey>, String> + Send + Sync>;


/// A host whose key the person has to look at.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HostPrompt {
    pub host: String,
    pub port: u16,
    pub keys: Vec<HostKey>,
}



#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Item {
    pub op: Op,
    pub spec: CloneSpec,
    pub url: RepoUrl,
    /// The folder inside the workspace.
    pub folder: String,
    pub auth: Auth,
    pub state: ItemState,
    pub job: Option<String>,
    /// The last line git printed (credentials removed).
    pub last: String,
    pub progress: Option<f32>,
    pub tries: u32,
}

impl Item {
    pub fn title(&self) -> String {
        format!("git {} {}", self.op.verb(), self.url.short())
    }
}

/// A batch of git jobs the tile started (a clone, a fetch, a pull or a push), as the tile drives it: the same methods as the agent API's
/// `GitBatch`, so the shell wraps one in the other. The tile looks at the items, ticks it, and answers its host-key questions.
pub trait Batch: Send {
    fn items(&self) -> Vec<Item>;
    fn phase(&self) -> Phase;
    /// Hosts whose key the person has to look at.
    fn prompts(&self) -> Vec<HostPrompt>;
    fn done(&self) -> usize;
    fn failed(&self) -> usize;
    fn pending(&self) -> bool;
    fn running_count(&self) -> usize;
    /// Does the work that is due (probe answers, queued items, finished jobs, project.json for cloned repositories).
    fn tick(&mut self);
    /// The person compared the fingerprint and trusts the host.
    fn trust_host(&mut self, host: &str, port: u16) -> Result<(), String>;
    fn refuse_host(&mut self, host: &str, port: u16);
    /// Makes a failed item run again.
    fn retry(&mut self, item: usize) -> bool;
    /// True once after entries were written into project.json.
    fn take_changed(&mut self) -> bool;
    /// The key service's folder (tests and the audit).
    fn agent_dir(&self) -> Option<std::path::PathBuf>;
    /// Tests: put an item into a state.
    fn set_state(&mut self, item: usize, state: ItemState);
}

// ---- the words of the address check and the picture of a running batch (KI-3902): what crosses the UI socket, plain data only

/// What the person typed into "Clone from address": words only (no folder of the computer, no key).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AddressWords {
    pub url: String,
    pub branch: String,
    pub depth: u32,
    /// The folder name the person chose; empty: from the address.
    pub folder: String,
    pub submodules: bool,
}

/// What is known about an address before anything runs (no network, nothing written): the kind in words, the host, the folder, the key line, whether an
/// SSH address has a key, and the lines of the card the person reads first.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AddressCard {
    pub kind: String,
    pub host: String,
    pub folder: String,
    pub key: String,
    pub key_ok: bool,
    pub lines: Vec<String>,
}

/// The sentence for an SSH address with no key.
pub const NO_KEY_SENTENCE: &str = "no key is set for this host: Settings → Developer → Git and SSH keys";

/// The address check, pure: `resolve` says which sign-in the address would use (the core asks its vault table; a test gives its own). A refusal is the
/// sentence the person reads.
pub fn address_card(ask: &AddressWords, root: &std::path::Path, allow_local: bool, resolve: &dyn Fn(&RepoUrl) -> Auth) -> Result<AddressCard, String> {
    use crate::gitsite;
    let raw = ask.url.trim();
    let low = raw.to_ascii_lowercase();
    if low.starts_with("http://") {
        return Err("http:// is not encrypted; use the https:// address".into());
    }
    if raw.contains('?') || raw.contains('#') {
        return Err("a repository address has no `?` or `#` part (a secret could hide in it): give the plain https:// address".into());
    }
    let url = gitsite::parse(raw, gitsite::ParseOptions { allow_local })?;
    let kind = match url.scheme {
        gitsite::Scheme::Local => "local folder".to_string(),
        gitsite::Scheme::Https => "https".to_string(),
        gitsite::Scheme::Ssh if low.starts_with("ssh://") => "ssh (ssh://)".to_string(),
        gitsite::Scheme::Ssh => "ssh (scp-style: user@host:path)".to_string(),
        gitsite::Scheme::Http => return Err("http:// is not encrypted; use the https:// address".into()),
    };
    let taken = std::collections::HashSet::new();
    let folder = gitsite::folder_for(root, &url, &ask.folder, &taken)?;
    let (key, key_ok) = if url.is_ssh() {
        match resolve(&url) {
            Auth::Key { id, .. } => (format!("your SSH key “{id}” from your vault, for {}", url.host), true),
            _ => (NO_KEY_SENTENCE.to_string(), false),
        }
    } else if url.scheme == gitsite::Scheme::Local {
        ("no sign-in: a folder on this computer".to_string(), true)
    } else {
        ("no key needed: signs in with the saved connection for this host, if there is one".to_string(), true)
    };
    let branch = if ask.branch.trim().is_empty() { "the default branch".to_string() } else { ask.branch.trim().to_string() };
    let mut lines = vec![
        format!("Clone {} into Repositories/{folder} on this computer.", gitsite::redact_url(&url.url)),
        format!("Understood as: {kind}{}", if url.host.is_empty() { String::new() } else { format!(", host {}", url.host) }),
        format!("Branch: {branch}; history: {}.", if ask.depth > 0 { "only the latest version" } else { "all of it" }),
        format!("Submodules: {}.", if ask.submodules { "cloned too (over https only)" } else { "not cloned" }),
        format!("Key: {key}."),
    ];
    if url.is_ssh() {
        lines.push("The host key is shown for you to compare before anything is copied; a host you refuse gets nothing.".into());
    }
    lines.push("The files come to this computer; nothing on the host changes.".into());
    Ok(AddressCard { kind, host: url.host.clone(), folder, key, key_ok, lines })
}

/// Everything the screen reads of a running batch, in one answer: the screen asks once for each tick.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BatchSnapshot {
    pub items: Vec<Item>,
    pub phase: Phase,
    pub prompts: Vec<HostPrompt>,
    pub done: usize,
    pub failed: usize,
    pub pending: bool,
    pub running_count: usize,
    /// Entries were written into project.json since the last snapshot (the core clears its flag when it answers).
    pub changed: bool,
}

impl BatchSnapshot {
    /// What a screen shows when the core cannot be asked any more: nothing runs, every unfinished item says why.
    pub fn lost(why: &str, mut last: BatchSnapshot) -> BatchSnapshot {
        for it in &mut last.items {
            if matches!(it.state, ItemState::Queued | ItemState::Running) {
                it.state = ItemState::Failed(why.to_string());
            }
        }
        last.failed = last.items.iter().filter(|i| matches!(i.state, ItemState::Failed(_))).count();
        last.done = last.items.iter().filter(|i| i.state == ItemState::Done).count();
        last.phase = Phase::Done;
        last.prompts.clear();
        last.pending = false;
        last.running_count = 0;
        last
    }
}
