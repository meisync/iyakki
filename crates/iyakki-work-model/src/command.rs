//! Commands and suggestions: the two things besides work that a master may send a host.
//!
//! * A **command** is typed. A host runs it only when its own allow-list names it; a free shell line needs the grant of the host's person
//!   for that one command (the rule of `dev shell`). The master's check is a courtesy; the host's check is the one that counts.
//! * A **suggestion** is words for the agent or the person on the host. It changes no state and starts nothing.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ids::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "snake_case")]
pub enum Command {
    /// Run the workspace's own test command, or a named profile of it.
    RunTests { profile: String },
    /// Build a named target of the workspace.
    Build { target: String },
    /// Fetch a branch from a remote the workspace already has.
    GitFetch { remote: String, branch: String },
    /// The last lines of the item's own log.
    CollectLogs { lines: u32 },
    /// The host's layer versions (F-UPD).
    LayerVersions,
    /// A free shell line. Never on an allow-list: it needs the host person's grant each time.
    Shell { line: String },
}

/// The names an allow-list may hold (`shell` is never one of them).
pub const LISTABLE: [&str; 5] = ["run_tests", "build", "git_fetch", "collect_logs", "layer_versions"];
pub const MAX_SHELL: usize = 8 * 1024;
pub const MAX_LOG_LINES: u32 = 400;

impl Command {
    /// The name the allow-list uses.
    pub fn name(&self) -> &'static str {
        match self {
            Command::RunTests { .. } => "run_tests",
            Command::Build { .. } => "build",
            Command::GitFetch { .. } => "git_fetch",
            Command::CollectLogs { .. } => "collect_logs",
            Command::LayerVersions => "layer_versions",
            Command::Shell { .. } => "shell",
        }
    }

    pub fn check(&self) -> WorkResult<()> {
        todo_check(self)
    }
}

/// What a host lets other members' commands do. Kept on the host, changed only by its person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostPolicy {
    /// Command names ([`Command::name`]) this host runs without asking. `shell` in this set means nothing.
    pub allowed: BTreeSet<String>,
    /// The host's person turned shell lines from the fleet on at all (the `shell` scope of developer mode). Even then every line asks:
    /// a shell item is always `always_ask`, and the yes of the host's person for that one card is the grant for that one command.
    #[serde(default)]
    pub shell_scope: bool,
}

impl HostPolicy {
    pub fn allowing(names: &[&str]) -> HostPolicy {
        HostPolicy { allowed: names.iter().map(|s| s.to_string()).collect(), shell_scope: false }
    }

    /// May this command run here? `Err` carries the words the host declines with.
    pub fn permits(&self, c: &Command) -> WorkResult<()> {
        todo_permits(self, c)
    }
}

/// Advice from the master (or its planner) about one item. Shown to the agent as guidance and to the person; never executed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: String,
    pub about: WorkId,
    pub text: String,
}

pub const MAX_SUGGESTION: usize = 2000;
pub const MAX_SUGGESTIONS_PER_ITEM: usize = 16;

/// A rough look for something that is a credential (a private key block, a long token after `token=`/`password=`, a known key prefix). The
/// real scan is the core's `credguard`; this one keeps the plain mistakes out of a pure model.
pub fn looks_secret(s: &str) -> bool {
    todo_secret(s)
}

/// Output of a command, made fit to travel and to be shown: at most `max_lines` lines (the last ones are kept: the end of a log is what
/// matters) and `max_bytes` bytes; a line that looks like a credential is replaced by a note, so a secret in a command's output is never
/// logged, sent or shown. Says in words when it cut something.
pub fn bound_output(s: &str, max_lines: usize, max_bytes: usize) -> String {
    todo_bound(s, max_lines, max_bytes)
}

fn plain_arg(what: &str, s: &str) -> WorkResult<()> {
    check_name(what, s, 128)?;
    if s.starts_with('-') {
        return Err(WorkError::new(ErrorCode::BadRequest, format!("{what}: a name, not a flag")));
    }
    Ok(())
}

fn todo_check(c: &Command) -> WorkResult<()> {
    match c {
        Command::RunTests { profile } => plain_arg("test profile", profile),
        Command::Build { target } => plain_arg("build target", target),
        Command::GitFetch { remote, branch } => plain_arg("remote", remote).and_then(|_| plain_arg("branch", branch)),
        Command::CollectLogs { lines } if *lines == 0 => Err(WorkError::new(ErrorCode::BadRequest, "log lines: at least 1")),
        Command::CollectLogs { lines } if *lines > MAX_LOG_LINES => Err(WorkError::new(ErrorCode::TooLarge, format!("log lines: at most {MAX_LOG_LINES}"))),
        Command::CollectLogs { .. } | Command::LayerVersions => Ok(()),
        Command::Shell { line } => {
            if line.trim().is_empty() {
                return Err(WorkError::new(ErrorCode::BadRequest, "an empty shell line"));
            }
            check_text("shell line", line, MAX_SHELL)?;
            if line.contains('\n') {
                return Err(WorkError::new(ErrorCode::BadRequest, "one shell line, one command"));
            }
            Ok(())
        }
    }
}

fn todo_permits(p: &HostPolicy, c: &Command) -> WorkResult<()> {
    c.check()?;
    match c {
        Command::Shell { .. } if p.shell_scope => Ok(()),
        Command::Shell { .. } => Err(WorkError::new(ErrorCode::NeedsGrant, "shell lines from other members are switched off on this computer")),
        _ if p.allowed.contains(c.name()) => Ok(()),
        _ => Err(WorkError::new(ErrorCode::NotAllowed, format!("this computer does not run the command {} for other members", c.name()))),
    }
}

fn todo_secret(s: &str) -> bool {
    if s.contains("-----BEGIN") && s.contains("PRIVATE KEY") {
        return true;
    }
    let low = s.to_ascii_lowercase();
    for key in ["password=", "passwd=", "token=", "secret=", "api_key=", "apikey=", "password:", "token:"] {
        let mut from = 0;
        while let Some(i) = low[from..].find(key) {
            let rest = low[from + i + key.len()..].trim_start();
            if rest.chars().take_while(|c| !c.is_whitespace()).count() >= 12 {
                return true;
            }
            from += i + key.len();
        }
    }
    let long_run = |prefix: &str, n: usize| s.match_indices(prefix).any(|(i, _)| s[i + prefix.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count() >= n);
    long_run("ghp_", 20) || long_run("sk-", 20) || long_run("AKIA", 16)
}

fn todo_bound(s: &str, max_lines: usize, max_bytes: usize) -> String {
    const NOTE: &str = "[cut: the earlier output is left out]\n";
    let lines: Vec<&str> = s.split_inclusive('\n').collect();
    let mut cut_lines = false;
    let kept = if lines.len() > max_lines.max(1) {
        cut_lines = true;
        &lines[lines.len() - max_lines.max(1)..]
    } else {
        &lines[..]
    };
    let mut body = String::new();
    for l in kept {
        if looks_secret(l) {
            body.push_str("[line withheld: it looks like a credential]");
            if l.ends_with('\n') {
                body.push('\n');
            }
        } else {
            body.push_str(l);
        }
    }
    if !cut_lines && body.len() <= max_bytes {
        return body;
    }
    let budget = max_bytes.saturating_sub(NOTE.len());
    let mut start = body.len().saturating_sub(budget);
    while start < body.len() && !body.is_char_boundary(start) {
        start += 1;
    }
    format!("{NOTE}{}", &body[start..])
}
