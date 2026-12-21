//! The port of the GIT app (the clones on this computer: where they stand, what changed, the log, the diffs): what the app `iyakki-app-git` may ask
//! of the core. The app never runs the git program, never reads a folder and never asks a host (the core rule): it is handed a [`GitPort`], and the
//! port is the shell's (the person's Repositories folder and the AI IDE's workspaces, read through git with nothing written and no network) or an
//! in-memory one ([`MemGit`]) in tests and in the browser preview. The port knows who is signed in and may refuse with a sentence.
//!
//! First slice (F-SDK-947): status and log, and the diff of a changed file or of a commit. Second slice (F-SDK-1520): the writes that stay on this
//! computer, stage and unstage (per file or all) and commit, as a [`GitOp`] that the port first PLANS ([`GitPort::plan`]: the card the person is asked
//! to confirm, or a refusal in words) and then RUNS ([`GitPort::run`]) only after the app's Material dialog was answered yes. The app never writes without
//! a plan; a port that cannot write (the defaults) says so in words.
//!
//! Third slice (F-SDK-1522, F-SDK-1182, F-SDK-1181, F-SDK-1184): more local writes in the same plan-then-run way (a commit with a sign-off line, amend the last commit,
//! create and switch a branch, stage chosen parts (hunks) of a file); the jobs that leave this computer (fetch, pull, push, clone) as a [`NetOp`] the port plans, starts and
//! reports on ([`JobState`]; a host key it has not seen before is a question to the person); the hosts the person connected and what they hold, read as [`Load`]s that turn from
//! `Loading` to `Ready` or `Failed` while the app asks again (the app never sees a token); and the reads of a clone as [`Load`]s too, so a slow disk never holds the screen.
//!
//! The plain data are written here (not the engine's model): the app and its fake need nothing but this file.

use crate::canvas::Image;
use std::cell::RefCell;
use std::rc::Rc;

/// The most commits one page of the log holds, and the most changed files the status lists.
pub const LOG_PAGE: usize = 50;
pub const CHANGES_MAX: usize = 500;

/// A repository on this computer. `id` is the port's own name for it (the app only hands it back).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloneInfo {
    pub id: String,
    pub name: String,
    /// `origin` with any credential taken out (empty: none).
    pub remote: String,
    /// The branch checked out (empty: none, detached or empty).
    pub branch: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl ChangeKind {
    /// The letter a status list shows.
    pub fn letter(self) -> char {
        match self {
            ChangeKind::Modified => 'M',
            ChangeKind::Added => 'A',
            ChangeKind::Deleted => 'D',
            ChangeKind::Renamed => 'R',
            ChangeKind::Untracked => '?',
            ChangeKind::Conflicted => 'U',
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            ChangeKind::Modified => "changed",
            ChangeKind::Added => "added",
            ChangeKind::Deleted => "deleted",
            ChangeKind::Renamed => "renamed",
            ChangeKind::Untracked => "new, not tracked",
            ChangeKind::Conflicted => "conflict",
        }
    }
}

/// One changed file of the working copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub kind: ChangeKind,
    pub staged: bool,
    pub unstaged: bool,
}

/// Where a clone stands: the branch, how far it is from its upstream, the changed files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Working {
    pub branch: String,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    /// The upstream is named but not known in this clone (no remote-tracking branch): ahead and behind are not 0, they are not known (F-SDK-7406).
    pub upstream_gone: bool,
    pub changes: Vec<Change>,
    /// Changed files beyond [`CHANGES_MAX`].
    pub more: usize,
    /// The names of the local branches (what a new or switched branch is checked against); empty when the port did not read them.
    pub branches: Vec<String>,
    /// The last commit of the branch (what an amend replaces); none when the port did not read it or there is none.
    pub last: Option<Commit>,
}

impl Working {
    pub fn clean(&self) -> bool {
        self.changes.is_empty() && self.more == 0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub author: String,
    /// Seconds since 1970.
    pub when: u64,
    pub message: String,
}

impl Commit {
    pub fn short(&self) -> String {
        self.sha.chars().take(7).collect()
    }
    pub fn subject(&self) -> String {
        self.message.lines().next().unwrap_or("").trim().to_string()
    }
}

/// What a line of a diff is, for its colour (the app maps each to a colour of the Look).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// `diff --git`, `index`, `---`, `+++`, mode lines.
    Meta,
    Hunk,
    Add,
    Del,
    Ctx,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffFile {
    pub name: String,
    /// `A` added, `D` deleted, `M` changed, `R` renamed.
    pub status: char,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub files: Vec<DiffFile>,
    /// The diff was larger than the port reads: no lines are kept.
    pub too_large: bool,
}

/// Read a unified diff (what `git diff` and `git show` print) into files and lines. Nothing else is trusted: a line that starts with none of the marks is context.
pub fn parse_unified(text: &str) -> Diff {
    let mut d = Diff::default();
    let mut cur: Option<DiffFile> = None;
    let mut in_hunk = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(f) = cur.take() {
                d.files.push(f);
            }
            let name = rest.split(" b/").last().unwrap_or(rest).trim().to_string();
            cur = Some(DiffFile { name, status: 'M', lines: vec![DiffLine { kind: LineKind::Meta, text: line.to_string() }], ..DiffFile::default() });
            in_hunk = false;
            continue;
        }
        let Some(f) = cur.as_mut() else { continue };
        if line.starts_with("@@") {
            in_hunk = true;
            f.lines.push(DiffLine { kind: LineKind::Hunk, text: line.to_string() });
        } else if in_hunk && line.starts_with('+') {
            f.added += 1;
            f.lines.push(DiffLine { kind: LineKind::Add, text: line.to_string() });
        } else if in_hunk && line.starts_with('-') {
            f.removed += 1;
            f.lines.push(DiffLine { kind: LineKind::Del, text: line.to_string() });
        } else if in_hunk {
            f.lines.push(DiffLine { kind: LineKind::Ctx, text: line.to_string() });
        } else {
            if line.starts_with("new file") {
                f.status = 'A';
            } else if line.starts_with("deleted file") {
                f.status = 'D';
            } else if line.starts_with("rename ") {
                f.status = 'R';
            } else if line.starts_with("Binary files") || line.starts_with("GIT binary patch") {
                f.binary = true;
            }
            f.lines.push(DiffLine { kind: LineKind::Meta, text: line.to_string() });
        }
    }
    if let Some(f) = cur {
        d.files.push(f);
    }
    d
}

/// `YYYY-MM-DD HH:MM` (UTC) from unix seconds, without a date library.
pub fn fmt_time(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

/// The most files a plan card lists (the rest are counted).
pub const PLAN_LIST: usize = 12;
/// The longest commit message the port takes.
pub const MESSAGE_MAX: usize = 4000;

/// F-SDK-5950: a pull request the Copilot cloud agent opened on the person's private mirror, as the Git app lists it to review (the diff is read-only; applying it
/// to a local branch is a separate yes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopilotItem {
    /// The task's id in the core's task book.
    pub task: String,
    pub number: u64,
    pub title: String,
    pub additions: u64,
    pub deletions: u64,
    /// `passing`, `failing`, `running` or `no checks`.
    pub ci: String,
}

impl CopilotItem {
    /// The label every screen shows over the diff: where it comes from, so it is never taken for the person's own change.
    pub fn label(&self) -> String {
        format!("From Copilot, mirror PR #{}: {}", self.number, self.title)
    }
}

/// What the Git app says when its port has no Copilot cloud results.
pub const NO_COPILOT: &str = "No Copilot cloud result is available here.";

/// A change of a repository on this computer that the person may ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitOp {
    /// Put these changed files in the next commit.
    Stage(Vec<String>),
    /// Put every changed file in the next commit.
    StageAll,
    /// Take these files out of the next commit (the files themselves are not touched).
    Unstage(Vec<String>),
    /// Commit what is staged, with this message.
    Commit(String),
    /// Commit what is staged, with this message and a `Signed-off-by` line of the person's own identity.
    CommitSigned(String),
    /// Replace the last commit with one that also holds what is staged; a new message when given (else the old one is kept). Never after the commit was pushed.
    Amend { message: Option<String>, signoff: bool },
    /// Make a branch from where this one is and switch to it (the changed files come along).
    CreateBranch(String),
    /// Switch to a local branch.
    SwitchBranch(String),
    /// Put chosen parts (hunks, numbered from 0 in the file's unstaged diff) of one changed file in the next commit.
    StageHunks { path: String, hunks: Vec<usize> },
}

impl GitOp {
    /// The same op with a sign-off line (a commit becomes a signed commit, an amend asks for one); every other op is as it was.
    pub fn signed(self) -> GitOp {
        match self {
            GitOp::Commit(m) => GitOp::CommitSigned(m),
            GitOp::Amend { message, .. } => GitOp::Amend { message, signoff: true },
            other => other,
        }
    }

    /// `stage`, `stage-all`, `unstage`, `commit`: the word the ask record and the audit line use.
    pub fn verb(&self) -> &'static str {
        match self {
            GitOp::Stage(_) => "stage",
            GitOp::StageAll => "stage-all",
            GitOp::Unstage(_) => "unstage",
            GitOp::Commit(_) | GitOp::CommitSigned(_) => "commit",
            GitOp::Amend { .. } => "amend",
            GitOp::CreateBranch(_) => "branch-create",
            GitOp::SwitchBranch(_) => "branch-switch",
            GitOp::StageHunks { .. } => "stage-hunks",
        }
    }
}

/// What a [`GitOp`] comes to, written for the dialog the person answers: nothing has changed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitPlan {
    pub title: String,
    pub lines: Vec<String>,
    /// The label of the confirming button (`Stage`, `Commit`).
    pub confirm: String,
}

impl GitPlan {
    /// The lines as one text (the dialog body, and what a chat card shows).
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
}

fn files_word(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

fn listed(rows: &[(char, &str)]) -> Vec<String> {
    let mut v: Vec<String> = rows.iter().take(PLAN_LIST).map(|(l, p)| format!("{l}  {p}")).collect();
    if rows.len() > PLAN_LIST {
        v.push(format!("and {} more", rows.len() - PLAN_LIST));
    }
    v
}

/// Check an op against where a clone stands and write its card; the one rule of every port (the in-memory one and the shell's). The refusals are sentences.
pub fn plan_for(w: &Working, op: &GitOp) -> Result<GitPlan, String> {
    let find = |p: &str| w.changes.iter().find(|c| c.path == p).ok_or_else(|| format!("{p} is not a changed file of this repository."));
    match op {
        GitOp::Stage(paths) | GitOp::Unstage(paths) => {
            let stage = matches!(op, GitOp::Stage(_));
            if paths.is_empty() {
                return Err("Choose a file first.".into());
            }
            let mut rows: Vec<(char, &str)> = Vec::new();
            for p in paths {
                let c = find(p)?;
                if stage && !c.unstaged {
                    return Err(format!("{p} is already staged."));
                }
                if !stage && !c.staged {
                    return Err(format!("{p} is not staged."));
                }
                if stage && c.kind == ChangeKind::Conflicted {
                    return Err(format!("{p} has a conflict: resolve it in the file first."));
                }
                rows.push((c.kind.letter(), c.path.as_str()));
            }
            let n = rows.len();
            let (verb, tail) = if stage { ("Stage", "They go into the next commit; nothing else changes.") } else { ("Unstage", "They leave the next commit; the files keep their changes.") };
            let mut lines = vec![format!("{verb} {}:", files_word(n))];
            lines.extend(listed(&rows));
            lines.push(tail.into());
            Ok(GitPlan { title: format!("{verb} {}", files_word(n)), lines, confirm: verb.into() })
        }
        GitOp::StageAll => {
            let rows: Vec<(char, &str)> = w.changes.iter().filter(|c| c.unstaged).map(|c| (c.kind.letter(), c.path.as_str())).collect();
            if rows.is_empty() {
                return Err("Nothing to stage: every change is staged already.".into());
            }
            if w.more > 0 {
                return Err(format!("{} more changed files are not listed here: stage them from a terminal or a smaller set.", w.more));
            }
            if w.changes.iter().any(|c| c.unstaged && c.kind == ChangeKind::Conflicted) {
                return Err("A file has a conflict: resolve it first.".into());
            }
            let mut lines = vec![format!("Stage {} (all that changed):", files_word(rows.len()))];
            lines.extend(listed(&rows));
            lines.push("They go into the next commit; nothing else changes.".into());
            Ok(GitPlan { title: format!("Stage {}", files_word(rows.len())), lines, confirm: "Stage".into() })
        }
        GitOp::Commit(message) => plan_commit(w, message, false),
        GitOp::CommitSigned(message) => plan_commit(w, message, true),
        GitOp::Amend { message, signoff } => plan_amend(w, message.as_deref(), *signoff),
        GitOp::CreateBranch(name) => {
            if !branch_name_ok(name) {
                return Err(format!("`{}` is not a name git takes for a branch (no spaces, no `..`, no `~ ^ : ? * [ \\`, no leading dash or slash).", name.trim()));
            }
            if w.branches.iter().any(|b| b == name) {
                return Err(format!("There is a branch {name} already: switch to it instead."));
            }
            if w.branch.is_empty() {
                return Err("No branch is checked out: switch to a branch first.".into());
            }
            let mut lines = vec![format!("Make branch {name} from {} and switch to it.", w.branch)];
            if w.clean() {
                lines.push("Nothing is changed in the working copy.".into());
            } else {
                lines.push(format!("{} come along unchanged: nothing is committed or lost.", files_word(w.changes.len() + w.more)));
            }
            lines.push("The branch stays on this computer until you push it.".into());
            Ok(GitPlan { title: format!("New branch {name}"), lines, confirm: "Create and switch".into() })
        }
        GitOp::SwitchBranch(name) => {
            if w.branches.is_empty() {
                return Err("The branches of this repository could not be read.".into());
            }
            if !w.branches.iter().any(|b| b == name) {
                return Err(format!("There is no local branch {name}."));
            }
            if *name == w.branch {
                return Err(format!("You are on {name} already."));
            }
            let mut lines = vec![format!("Switch from {} to {name}.", if w.branch.is_empty() { "no branch" } else { w.branch.as_str() })];
            if w.clean() {
                lines.push("Nothing is changed in the working copy.".into());
            } else {
                lines.push(format!("{} changed: the ones that do not clash come along; if git would have to overwrite one it stops and nothing changes.", files_word(w.changes.len() + w.more)));
            }
            Ok(GitPlan { title: format!("Switch to {name}"), lines, confirm: "Switch".into() })
        }
        GitOp::StageHunks { path, hunks } => {
            let c = find(path)?;
            if hunks.is_empty() {
                return Err("Choose at least one part first.".into());
            }
            if c.kind != ChangeKind::Modified || !c.unstaged {
                return Err(format!("{path} has no separate parts to stage: stage the whole file."));
            }
            let mut sorted = hunks.clone();
            sorted.sort_unstable();
            sorted.dedup();
            let n = sorted.len();
            let lines = vec![format!("Stage {n} part{} of {path}:", if n == 1 { "" } else { "s" }), sorted.iter().map(|h| format!("part {}", h + 1)).collect::<Vec<_>>().join(", "), "The rest of the file stays unstaged.".into()];
            Ok(GitPlan { title: format!("Stage {n} part{} of {path}", if n == 1 { "" } else { "s" }), lines, confirm: "Stage".into() })
        }
    }
}

fn plan_commit(w: &Working, message: &str, signoff: bool) -> Result<GitPlan, String> {
    let msg = message.trim();
    if msg.is_empty() {
        return Err("Write a message for the commit first.".into());
    }
    if msg.chars().count() > MESSAGE_MAX || msg.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err("The message is too long or has characters a message cannot hold.".into());
    }
    if w.branch.is_empty() {
        return Err("No branch is checked out: switch to a branch before you commit.".into());
    }
    if w.changes.iter().any(|c| c.kind == ChangeKind::Conflicted) {
        return Err("A file has a conflict: resolve it first.".into());
    }
    let rows: Vec<(char, &str)> = w.changes.iter().filter(|c| c.staged).map(|c| (c.kind.letter(), c.path.as_str())).collect();
    if rows.is_empty() {
        return Err("Nothing is staged: stage the files to commit first.".into());
    }
    let mut lines = vec![format!("Commit {} on {}:", files_word(rows.len()), w.branch)];
    lines.extend(listed(&rows));
    let later = w.changes.iter().filter(|c| c.staged && c.unstaged).count();
    if later > 0 {
        lines.push(format!("{} of them changed again after staging: only the staged part is committed.", files_word(later)));
    }
    lines.push(format!("Message: {}", msg.lines().next().unwrap_or("")));
    if signoff {
        lines.push("A Signed-off-by line with your name and e-mail from your Git settings is added.".into());
    }
    lines.push("Nothing is pushed: the commit stays on this computer.".into());
    Ok(GitPlan { title: format!("Commit {} on {}", files_word(rows.len()), w.branch), lines, confirm: "Commit".into() })
}

fn plan_amend(w: &Working, message: Option<&str>, signoff: bool) -> Result<GitPlan, String> {
    let msg = message.map(str::trim).filter(|m| !m.is_empty());
    if let Some(m) = msg {
        if m.chars().count() > MESSAGE_MAX || m.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err("The message is too long or has characters a message cannot hold.".into());
        }
    }
    if w.branch.is_empty() {
        return Err("No branch is checked out: switch to a branch first.".into());
    }
    if w.changes.iter().any(|c| c.kind == ChangeKind::Conflicted) {
        return Err("A file has a conflict: resolve it first.".into());
    }
    let Some(last) = &w.last else { return Err("There is no commit on this branch to amend.".into()) };
    if !w.upstream.is_empty() && w.ahead == 0 {
        return Err(format!("The last commit ({}) is already on {}: changing it would need a force-push, which this app never does. Make a new commit instead.", last.short(), w.upstream));
    }
    let rows: Vec<(char, &str)> = w.changes.iter().filter(|c| c.staged).map(|c| (c.kind.letter(), c.path.as_str())).collect();
    if rows.is_empty() && msg.is_none() && !signoff {
        return Err("Nothing to change: stage files to add to the commit, or write a new message.".into());
    }
    let mut lines = vec![format!("Replace the last commit {} \"{}\" on {}:", last.short(), last.subject(), w.branch)];
    if rows.is_empty() {
        lines.push("No file is added: only the message or the sign-off changes.".into());
    } else {
        lines.push(format!("{} join it:", files_word(rows.len())));
        lines.extend(listed(&rows));
    }
    match msg {
        Some(m) => lines.push(format!("New message: {}", m.lines().next().unwrap_or(""))),
        None => lines.push("The message stays as it is.".into()),
    }
    if signoff {
        lines.push("A Signed-off-by line with your name and e-mail from your Git settings is added.".into());
    }
    lines.push("Nothing is pushed. The old commit is replaced by a new one with another id.".into());
    Ok(GitPlan { title: format!("Amend {}", last.short()), lines, confirm: "Amend".into() })
}

/// Whether git takes `name` for a new branch (the rules of `git check-ref-format`, shortened to the ones that matter for a name typed by hand).
pub fn branch_name_ok(name: &str) -> bool {
    let n = name;
    !n.is_empty()
        && n.len() <= 200
        && n != "@"
        && !n.starts_with(['-', '/', '.'])
        && !n.ends_with(['/', '.'])
        && !n.ends_with(".lock")
        && !n.contains("..")
        && !n.contains("//")
        && !n.contains("@{")
        && !n.contains("/.")
        && !n.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | '"' | '\'' | '`' | '$' | ';' | '|' | '&' | '<' | '>'))
}

/// The header lines and the hunks of the unstaged diff of ONE file (`None`: it is not a diff of exactly one file, or it has no hunk).
pub fn split_hunks(raw: &str) -> Option<(Vec<&str>, Vec<Vec<&str>>)> {
    if raw.lines().filter(|l| l.starts_with("diff --git ")).count() != 1 {
        return None;
    }
    let mut head = Vec::new();
    let mut hunks: Vec<Vec<&str>> = Vec::new();
    for l in raw.lines() {
        if l.starts_with("@@") {
            hunks.push(vec![l]);
        } else if let Some(h) = hunks.last_mut() {
            h.push(l);
        } else {
            head.push(l);
        }
    }
    (!hunks.is_empty()).then_some((head, hunks))
}

/// A patch of the chosen hunks (numbered from 0) of a one-file diff, for `git apply --cached --recount`.
pub fn hunk_patch(raw: &str, chosen: &[usize]) -> Result<String, String> {
    let (head, hunks) = split_hunks(raw).ok_or("This file has no parts that can be staged one by one.")?;
    let mut idx: Vec<usize> = chosen.to_vec();
    idx.sort_unstable();
    idx.dedup();
    if idx.is_empty() {
        return Err("Choose at least one part first.".into());
    }
    if let Some(bad) = idx.iter().find(|i| **i >= hunks.len()) {
        return Err(format!("Part {} does not exist: the file has {}.", bad + 1, hunks.len()));
    }
    let mut out: Vec<&str> = head;
    for i in idx {
        out.extend(hunks[i].iter().copied());
    }
    let mut p = out.join("\n");
    p.push('\n');
    Ok(p)
}

pub use crate::k8s::Load;

/// One local branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BranchRow {
    pub name: String,
    pub current: bool,
    /// The branch the remote calls its default.
    pub default: bool,
    pub sha: String,
    pub subject: String,
    /// Seconds since 1970 of its last commit (0: not known).
    pub when: u64,
}

/// A job that leaves this computer (or needs the network): the person's yes comes first, the port runs it and reports on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetOp {
    /// Ask the host what is new (nothing in the working copy changes).
    Fetch,
    /// Bring in what the host has, fast-forward only (never a merge, never a rebase).
    Pull,
    /// Send the checked out branch to its origin (never forced).
    Push,
    /// Copy a repository of a connection into the Repositories folder. `host` is a [`HostRow::id`], `full` the repository's name on the host.
    Clone { host: String, full: String, submodules: bool },
    /// Copy a repository from an address the person typed ("Clone from address…"). The port checks the address and the key first
    /// ([`GitPort::address_plan`]); the clone then runs as a job like the others.
    CloneAddress(AddressAsk),
}

impl NetOp {
    /// `fetch`, `pull`, `push`, `clone`: the word the audit line and the chat tool use.
    pub fn verb(&self) -> &'static str {
        match self {
            NetOp::Fetch => "fetch",
            NetOp::Pull => "pull",
            NetOp::Push => "push",
            NetOp::Clone { .. } | NetOp::CloneAddress(_) => "clone",
        }
    }
}

/// What the person typed in "Clone from address…": the address as written, the branch (empty: the default), the depth (0: all the
/// history, 1: only the latest version), the folder name (empty: from the address) and whether the submodules come too.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressAsk {
    pub url: String,
    pub branch: String,
    pub depth: u32,
    pub folder: String,
    pub submodules: bool,
}

/// What the port says about an address before anything runs (no network, nothing changed): the kind it understood (in words), the host,
/// the folder it would use, the key line, whether an SSH address has a key (`key_ok`; without one the clone is refused), and the lines
/// of the card the person reads first. A refused address is an `Err` sentence instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressPlan {
    pub kind: String,
    pub host: String,
    pub folder: String,
    pub key: String,
    pub key_ok: bool,
    pub lines: Vec<String>,
}

/// A host the person has not seen before: its key to compare before anything is sent to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostAsk {
    pub host: String,
    pub port: u16,
    /// `ssh-ed25519 SHA256:...` lines, one for each key it presented.
    pub fingerprints: Vec<String>,
}

/// How the job stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobState {
    Idle,
    Running { title: String, lines: Vec<String> },
    /// Waiting for the person to trust the host or not ([`GitPort::decide_host`]).
    HostKey(HostAsk),
    Done { title: String, result: Result<String, String> },
}

/// One connection the person made to a git host (its token is in the vault and never reaches the app).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRow {
    pub id: String,
    pub name: String,
    /// `GitHub`, `GitLab`, `Gitea` ...
    pub kind: String,
    /// `github.com`.
    pub host: String,
    /// How it signs in, in words (`token in the vault`, `no sign-in`, `SSH key`).
    pub auth: String,
    /// The last test of the connection: `Some(true)` it worked, `Some(false)` it did not, none: never tested.
    pub tested: Option<bool>,
    /// What the last test said.
    pub test_note: String,
    /// The host has an API the app can browse (a plain SSH server has none).
    pub browsable: bool,
}

/// One repository of a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoRow {
    pub full_name: String,
    pub description: String,
    pub default_branch: String,
    pub private: bool,
    /// Seconds since 1970 of the last update (0: not known).
    pub updated: u64,
    pub stars: Option<u64>,
    pub license: String,
    pub archived: bool,
    pub fork: bool,
    pub size_kb: Option<u64>,
    /// The address to clone over SSH, as the host gave it (empty: the host gave none). Words only, never a key (F-SDK-7484).
    pub ssh_url: String,
    /// The address to clone over HTTP(S), as the host gave it, with the connection's own scheme and port (empty: the host gave none; the app then builds one from the host name) (KI-26400).
    pub clone_url: String,
    /// The address of the repository's page, as the host gave it (empty: the host gave none) (KI-26400).
    pub web_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoPage {
    pub rows: Vec<RepoRow>,
    /// The host has more after these.
    pub more: bool,
}

/// One entry of a directory of a repository on a host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub name: String,
    /// From the repository's root.
    pub path: String,
    pub dir: bool,
    /// Bytes (0: not known).
    pub size: u64,
}

/// A file of a repository on a host, as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileView {
    /// Text, one line each.
    Text(Vec<String>),
    /// Not text (a picture, a program): what it is and its size in bytes.
    Binary { what: String, size: u64 },
    /// Larger than the port reads.
    TooBig(u64),
    /// F-SDK-7484: a picture, decoded by the port (the app holds no decoder) to pixels within the SDK's image limit: the pixels, the file's size in bytes and its own size in
    /// pixels (what the page says). A port that cannot decode gives `Binary` as before. To remove: this variant, `Pic`, the page's picture and the host's decode.
    Picture { pic: Pic, size: u64, original: (u32, u32) },
}

/// A decoded picture of a file, equal to another when it is the same size and the same picture number (bytes are not compared: they can be a megabyte).
#[derive(Clone, Debug)]
pub struct Pic(pub Image);

impl PartialEq for Pic {
    fn eq(&self, o: &Pic) -> bool {
        (self.0.width, self.0.height, self.0.seq, self.0.data.len()) == (o.0.width, o.0.height, o.0.seq, o.0.data.len())
    }
}

impl Eq for Pic {}

/// A branch or a tag of a repository on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefRow {
    pub name: String,
    pub sha: String,
    pub subject: String,
    pub default: bool,
    pub when: u64,
}

/// An issue or a pull request of a repository on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueRow {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub author: String,
    pub when: u64,
    pub labels: Vec<String>,
    pub body: String,
    pub pr: bool,
    pub comments: u64,
}

/// One comment under an issue or a pull request (F-SDK-7484), read only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentRow {
    pub author: String,
    pub when: u64,
    pub body: String,
}

/// The branches and the tags of a repository on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refs {
    pub branches: Vec<RefRow>,
    pub tags: Vec<RefRow>,
}

/// What the GIT app asks of the core. Everything but [`GitPort::plan`] and [`GitPort::run`] is a read; the port refuses with a sentence (not signed in,
/// the folder is gone, git is not on this system). `id` is a [`CloneInfo::id`].
pub trait GitPort {
    /// The clones on this computer: the person's Repositories folder and the AI IDE's workspaces, sorted by name.
    fn clones(&mut self) -> Result<Vec<CloneInfo>, String>;
    /// Where one clone stands (one `git status`; takes no lock, never touches the network).
    fn working(&mut self, id: &str) -> Result<Working, String>;
    /// `n` commits of the checked out branch after skipping `skip` (newest first), and whether more follow.
    fn log(&mut self, id: &str, skip: usize, n: usize) -> Result<(Vec<Commit>, bool), String>;
    /// What a commit changed.
    fn commit_diff(&mut self, id: &str, sha: &str) -> Result<Diff, String>;
    /// What a changed file differs by against the last commit (staged and not staged together).
    fn change_diff(&mut self, id: &str, path: &str) -> Result<Diff, String>;
    /// Put text in the shell's copy slot.
    fn copy(&mut self, text: &str);
    /// What an op would do, as the card the person confirms, or why it cannot be done. Changes nothing. A port that cannot write says so.
    fn plan(&mut self, _id: &str, _op: &GitOp) -> Result<GitPlan, String> {
        Err("This computer does not change repositories from here.".into())
    }
    /// Do an op the person confirmed; the answer is the sentence to show (`Committed 1a2b3c4 on main.`). The port checks the op again.
    fn run(&mut self, _id: &str, _op: &GitOp) -> Result<String, String> {
        Err("This computer does not change repositories from here.".into())
    }

    /// [`GitPort::run`] that never holds the screen: `Loading` while the write is on its way (the app asks again on its next beat with the same op and
    /// the port does not start it twice), `Ready(sentence)` or `Failed(sentence)` when it ended. [`GitPort::cancel_reads`] drops it.
    fn run_load(&mut self, id: &str, op: &GitOp) -> Load<String> {
        match self.run(id, op) {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }

    // ---- the third slice: every method has a default that says in words that this host cannot do it
    /// The local branches of a clone.
    fn branches(&mut self, _id: &str) -> Result<Vec<BranchRow>, String> {
        Err("The branches are not available here.".into())
    }
    /// F-SDK-5950: the pull requests the Copilot cloud agent opened for the person (from the core's task book); none by default.
    fn copilot_tasks(&mut self) -> Vec<CopilotItem> {
        Vec::new()
    }
    /// F-SDK-5950: one pull request's diff, read-only.
    fn copilot_diff(&mut self, _task: &str) -> Result<Diff, String> {
        Err(NO_COPILOT.into())
    }
    /// F-SDK-5950: what applying the pull request to the clone `id` comes to, for the card; nothing changes.
    fn copilot_plan(&mut self, _id: &str, _task: &str) -> Result<GitPlan, String> {
        Err(NO_COPILOT.into())
    }
    /// F-SDK-5950: apply it onto a new LOCAL branch of the clone (after the person's yes on the card). Nothing is pushed.
    fn copilot_apply(&mut self, _id: &str, _task: &str) -> Result<String, String> {
        Err(NO_COPILOT.into())
    }
    /// The parts (hunks) of a changed file that are not staged yet, as a diff of that file alone.
    fn unstaged_diff(&mut self, _id: &str, _path: &str) -> Result<Diff, String> {
        Err("The parts of a file are not available here.".into())
    }
    /// What the port says about an address for "Clone from address…": the kind, the host, the folder, the key and the card lines, or the
    /// refusal in words (http://, a password or token in the address, an address that is not one). Changes nothing and sends nothing.
    fn address_plan(&mut self, _ask: &AddressAsk) -> Result<AddressPlan, String> {
        Err("This computer does not clone from an address here.".into())
    }
    /// Registers the clone made in the Repositories folder as an AI IDE workspace; returns the sentence to say.
    fn open_as_workspace(&mut self, _folder: &str) -> Result<String, String> {
        Err("This computer cannot open a workspace here.".into())
    }
    /// The card of a job that needs the network, or why it cannot be done. Changes nothing, sends nothing. `id` is the clone (empty for a clone of a host's repository).
    fn plan_net(&mut self, _id: &str, _op: &NetOp) -> Result<GitPlan, String> {
        Err("This computer does not reach git hosts from here.".into())
    }
    /// Start a job the person said yes to; returns at once and [`GitPort::job`] tells how it goes. The port checks it again.
    fn start_net(&mut self, _id: &str, _op: &NetOp) -> Result<(), String> {
        Err("This computer does not reach git hosts from here.".into())
    }
    /// How the last job stands.
    fn job(&mut self) -> JobState {
        JobState::Idle
    }
    /// The person compared the host's key and trusts it (or not).
    fn decide_host(&mut self, _trust: bool) {}
    /// Stop waiting for the job. What git had already started may finish in the background; the port says so in the answer it gives.
    fn cancel_job(&mut self) -> String {
        String::new()
    }
    /// The clones, read without holding the screen: `Loading` while the answer is on its way.
    fn clones_load(&mut self) -> Load<Vec<CloneInfo>> {
        match self.clones() {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }
    /// Where a clone stands, read without holding the screen.
    fn working_load(&mut self, id: &str) -> Load<Working> {
        match self.working(id) {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }
    /// A page of the log, read without holding the screen.
    fn log_load(&mut self, id: &str, skip: usize, n: usize) -> Load<(Vec<Commit>, bool)> {
        match self.log(id, skip, n) {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }
    /// Drop the reads that are on their way (the person pressed Cancel); the next ask starts again.
    fn cancel_reads(&mut self) {}

    // ---- the hosts the person connected (a token never leaves the core)
    fn hosts(&mut self) -> Vec<HostRow> {
        Vec::new()
    }
    /// One page (from 1) of the repositories the connection can see.
    fn host_repos(&mut self, _host: &str, _page: usize) -> Load<RepoPage> {
        Load::Failed("Git hosts are not available here.".into())
    }
    /// A directory of a repository at a branch or tag (`rf`; empty: the default branch); `path` empty is the root.
    fn repo_dir(&mut self, _host: &str, _full: &str, _rf: &str, _path: &str) -> Load<Vec<FileRow>> {
        Load::Failed("Git hosts are not available here.".into())
    }
    fn repo_file(&mut self, _host: &str, _full: &str, _rf: &str, _path: &str, _size: u64) -> Load<FileView> {
        Load::Failed("Git hosts are not available here.".into())
    }
    fn repo_refs(&mut self, _host: &str, _full: &str) -> Load<Refs> {
        Load::Failed("Git hosts are not available here.".into())
    }
    /// The issues (or the pull requests) of a repository, read only.
    fn repo_issues(&mut self, _host: &str, _full: &str, _pulls: bool) -> Load<Vec<IssueRow>> {
        Load::Failed("Git hosts are not available here.".into())
    }
    /// A later page (2, 3, ...) of the issues (or the pull requests) of a repository, read only (F-SDK-7484): page 1 is [`GitPort::repo_issues`]. A port that has
    /// no pages says there are none (an empty page), which the app takes as "that was all".
    fn repo_issues_more(&mut self, _host: &str, _full: &str, _pulls: bool, _page: usize) -> Load<Vec<IssueRow>> {
        Load::Ready(Vec::new())
    }
    /// The comments of one issue or pull request (`number`), oldest first, read only (F-SDK-7484).
    fn repo_issue_comments(&mut self, _host: &str, _full: &str, _number: u64) -> Load<Vec<CommentRow>> {
        Load::Failed("The comments are not available here.".into())
    }
    /// F-SDK-9975: the picture a README shows at `address` (as written in the README: a path of the repository or a web address), decoded by the port to pixels within the
    /// SDK's image limit; `None` when the port cannot or will not (the page then keeps the picture's words). The port decides what may be fetched; the app never does.
    fn readme_picture(&mut self, _host: &str, _full: &str, _readme: &str, _address: &str) -> Option<crate::canvas::Image> {
        None
    }
    /// F-SDK-9975b: is the picture at `address` (a web address, fetched after the person's yes) still on its way? The app then asks `readme_picture` again on a later beat instead of
    /// giving up; a port that answers at once says `false`. The open call never waits for a fetch.
    fn readme_picture_busy(&mut self, _address: &str) -> bool {
        false
    }
}

/// How many issues (or pull requests) a host gives on one page. A first page that is full means there may be a next one; a short page is the last.
pub const ISSUE_PAGE: usize = 50;

#[derive(Default)]
struct MemClone {
    info: Option<CloneInfo>,
    working: Working,
    commits: Vec<Commit>,
    commit_diffs: Vec<(String, String)>,
    change_diffs: Vec<(String, String)>,
    branches: Vec<BranchRow>,
    unstaged: Vec<(String, String)>,
}

/// What a finished job does to the in-memory world.
struct Pending {
    id: String,
    op: NetOp,
}

#[derive(Default)]
struct Mem {
    clones: Vec<MemClone>,
    fail: Option<String>,
    asked: Vec<String>,
    copied: Vec<String>,
    hosts: Vec<HostRow>,
    repos: Vec<(String, Vec<RepoRow>)>,
    dirs: Vec<(String, Vec<FileRow>)>,
    files: Vec<(String, FileView)>,
    refs: Vec<(String, Refs)>,
    issues: Vec<(String, Vec<IssueRow>)>,
    comments: Vec<(String, Vec<CommentRow>)>,
    /// F-SDK-9975: the pictures a README can show, by host, repository and address.
    readme_pictures: Vec<(String, crate::canvas::Image)>,
    /// F-SDK-9975b: pictures that arrive late: by key, the picture and how many times it was asked (it is given from the second ask on, as a fetch on a thread is).
    late_pictures: Vec<(String, crate::canvas::Image, u32)>,
    /// How many host reads and local reads still answer `Loading` before the answer comes.
    slow_reads: u32,
    slow_local: u32,
    slow_writes: u32,
    /// The job: its state, how many asks of `job()` it still takes, a host key it waits on, a failure it ends with, and what it does when it ends well.
    job: Option<JobState>,
    job_ticks: u32,
    job_slow: u32,
    host_key: Option<HostAsk>,
    job_fail: Option<String>,
    pending: Option<Pending>,
    trusted: Vec<String>,
    /// Hosts the person has an SSH key for (the fake's vault).
    ssh_keys: Vec<String>,
    /// Folders registered as AI IDE workspaces.
    workspaces: Vec<String>,
    /// F-SDK-5950: the Copilot cloud results (item, its unified diff).
    copilot: Vec<(CopilotItem, String)>,
}

/// The address rules of the in-memory port, the same sentences as the shell's (the shell's parser is the real one; this is the fake's copy).
/// `Err` is the refusal in words; `Ok((kind, host, path))` is what the address is understood as.
fn fake_address(raw: &str) -> Result<(String, String, String), String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("the address is empty".into());
    }
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("an address has no spaces or control characters".into());
    }
    let low = s.to_ascii_lowercase();
    if low.starts_with("http://") {
        return Err("http:// is not encrypted; use the https:// address".into());
    }
    if let Some((scheme, rest)) = s.split_once("://") {
        let (auth, path) = rest.split_once('/').unwrap_or((rest, ""));
        if auth.contains('@') && auth.split_once('@').is_some_and(|(c, _)| c.contains(':')) {
            return Err("a password or token cannot be part of an address: remove it and add it in Settings → Git and SSH keys".into());
        }
        let host = auth.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
        if host.is_empty() || path.is_empty() {
            return Err("the address has no host or no repository path".into());
        }
        return match scheme.to_ascii_lowercase().as_str() {
            "https" => Ok(("https".into(), host, path.to_string())),
            "ssh" => Ok(("ssh (ssh://)".into(), host, path.to_string())),
            other => Err(format!("`{other}://` is not supported; use https:// or ssh://")),
        };
    }
    if s.starts_with('/') {
        return Ok(("local folder".into(), String::new(), s.to_string()));
    }
    if let Some((left, path)) = s.split_once(':') {
        if !left.contains('/') && !path.is_empty() {
            let host = left.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
            return Ok(("ssh (scp-style: user@host:path)".into(), host, path.trim_start_matches('/').to_string()));
        }
    }
    Err("that is not a repository address: use https://host/owner/repo.git or git@host:owner/repo.git".into())
}

/// The plan of an address against the fake's vault (see [`GitPort::address_plan`]).
fn fake_plan(m: &Mem, ask: &AddressAsk) -> Result<AddressPlan, String> {
    let (kind, host, path) = fake_address(&ask.url)?;
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let base = last.strip_suffix(".git").unwrap_or(last).to_string();
    let base = if base.is_empty() { "repo".to_string() } else { base };
    let folder = if ask.folder.trim().is_empty() { base } else { ask.folder.trim().to_string() };
    if folder.contains('/') || folder.starts_with('.') {
        return Err(format!("`{folder}` is not a folder name: use a plain name; the repository is cloned inside Repositories"));
    }
    let ssh = kind.starts_with("ssh");
    let (key, key_ok) = if ssh {
        if m.ssh_keys.iter().any(|h| *h == host) {
            (format!("your SSH key from your vault, for {host}"), true)
        } else {
            ("no key is set for this host: Settings → Developer → Git and SSH keys".to_string(), false)
        }
    } else if kind == "local folder" {
        ("no sign-in: a folder on this computer".to_string(), true)
    } else {
        ("no key needed: signs in with the saved connection for this host, if there is one".to_string(), true)
    };
    let branch = if ask.branch.trim().is_empty() { "the default branch".to_string() } else { ask.branch.trim().to_string() };
    let mut lines = vec![
        format!("Clone {} into Repositories/{folder} on this computer.", ask.url.trim()),
        format!("Understood as: {kind}{}", if host.is_empty() { String::new() } else { format!(", host {host}") }),
        format!("Branch: {branch}; history: {}.", if ask.depth > 0 { "only the latest version" } else { "all of it" }),
        format!("Submodules: {}.", if ask.submodules { "cloned too (over https only)" } else { "not cloned" }),
        format!("Key: {key}."),
    ];
    if ssh {
        lines.push("The host key is shown for you to compare before anything is copied; a host you refuse gets nothing.".into());
    }
    lines.push("The files come to this computer; nothing on the host changes.".into());
    Ok(AddressPlan { kind, host, folder, key, key_ok, lines })
}

/// How many repositories a page of the fake host holds.
pub const MEM_REPO_PAGE: usize = 30;

/// An in-memory port. Clones share state, so a test keeps a handle while the app owns the other; every ask is recorded in [`MemGit::asked`].
#[derive(Clone, Default)]
pub struct MemGit(Rc<RefCell<Mem>>);

impl MemGit {
    pub fn new() -> MemGit {
        MemGit::default()
    }

    /// A made-up account for the preview and the pictures: three clones, one with changes and a log.
    pub fn demo() -> MemGit {
        let m = MemGit::new();
        let mut web = Working { branch: "main".into(), upstream: "origin/main".into(), ahead: 2, behind: 1, ..Working::default() };
        web.changes = vec![
            Change { path: "src/main.rs".into(), kind: ChangeKind::Modified, staged: false, unstaged: true },
            Change { path: "src/lib.rs".into(), kind: ChangeKind::Modified, staged: true, unstaged: false },
            Change { path: "docs/notes.md".into(), kind: ChangeKind::Untracked, staged: false, unstaged: true },
            Change { path: "old.txt".into(), kind: ChangeKind::Deleted, staged: true, unstaged: false },
        ];
        let id = m.add_clone("website", "https://git.example.org/team/website.git", web);
        m.set_log(&id, (0..60).map(|i| Commit { sha: format!("{:040x}", 0xabc0_0000u64 + i), author: if i % 2 == 0 { "Amy" } else { "Ben" }.into(), when: 1_791_335_444 - i * 3600, message: format!("Change number {i}\n\nA longer explanation of change number {i}.") }).collect());
        m.set_change_diff(&id, "src/main.rs", "diff --git a/src/main.rs b/src/main.rs\nindex 1111111..2222222 100644\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,5 +1,6 @@\n fn main() {\n-    println!(\"hello\");\n+    println!(\"hello, world\");\n+    run();\n }\n \n fn run() {}\n");
        m.set_commit_diff(&id, &format!("{:040x}", 0xabc0_0000u64), "diff --git a/README.md b/README.md\nnew file mode 100644\n--- /dev/null\n+++ b/README.md\n@@ -0,0 +1,2 @@\n+# Website\n+The site.\n");
        let tidy = Working { branch: "trunk".into(), ..Working::default() };
        m.add_clone("notes", "", tidy);
        let busy = Working { branch: "feature/search".into(), upstream: "origin/feature/search".into(), behind: 4, ..Working::default() };
        m.add_clone("tools", "git@git.example.org:team/tools.git", busy);
        m.set_branches("website", &["main", "feature/search"]);
        m.set_branches("notes", &["trunk"]);
        m.set_branches("tools", &["feature/search", "main"]);
        m.set_unstaged_diff("website", "src/main.rs", "diff --git a/src/main.rs b/src/main.rs\nindex 1111111..2222222 100644\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,4 +1,4 @@\n fn main() {\n-    println!(\"hello\");\n+    println!(\"hello, world\");\n }\n \n@@ -20,3 +20,4 @@\n fn run() {\n+    log();\n }\n");
        m
    }

    /// What a clone looks like to a reader: the working state with its branches and its last commit filled in when the clone has them.
    fn seen(c: &MemClone) -> Working {
        let mut w = c.working.clone();
        if !c.branches.is_empty() {
            w.branches = c.branches.iter().map(|b| b.name.clone()).collect();
            w.last = c.commits.first().cloned();
        }
        w
    }

    /// A commit was made: what was staged leaves the list, an added file is a tracked one that is no longer in it.
    fn committed(c: &mut MemClone) {
        c.working.changes.retain(|ch| ch.unstaged);
        for ch in &mut c.working.changes {
            ch.staged = false;
            if ch.kind == ChangeKind::Added {
                ch.kind = ChangeKind::Untracked;
            }
        }
    }

    /// The branches of a clone (the current one is the clone's own branch).
    /// F-SDK-5950: a Copilot cloud result for the app to list (the item and its unified diff).
    pub fn add_copilot(&self, item: CopilotItem, diff: &str) {
        self.0.borrow_mut().copilot.push((item, diff.to_string()));
    }

    pub fn set_branches(&self, id: &str, names: &[&str]) {
        self.with_clone(id, |c| {
            let cur = c.working.branch.clone();
            c.branches = names.iter().map(|n| BranchRow { name: (*n).into(), current: *n == cur, default: *n == "main" || *n == "trunk", sha: format!("{:040x}", n.len()), subject: format!("Work on {n}"), when: 1_791_000_000 }).collect();
            c.working.branches = names.iter().map(|n| (*n).to_string()).collect();
        });
    }

    /// The raw unified diff of the parts of a file that are not staged (what `unstaged_diff` answers).
    pub fn set_unstaged_diff(&self, id: &str, path: &str, unified: &str) {
        self.with_clone(id, |c| {
            c.unstaged.retain(|(p, _)| p != path);
            c.unstaged.push((path.into(), unified.into()));
        });
    }

    pub fn add_host(&self, row: HostRow) {
        self.0.borrow_mut().hosts.push(row);
    }

    pub fn set_host_repos(&self, host: &str, rows: Vec<RepoRow>) {
        let mut m = self.0.borrow_mut();
        m.repos.retain(|(h, _)| h != host);
        m.repos.push((host.into(), rows));
    }

    pub fn set_dir(&self, host: &str, full: &str, path: &str, rows: Vec<FileRow>) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}|{path}");
        m.dirs.retain(|(x, _)| *x != k);
        m.dirs.push((k, rows));
    }

    pub fn set_file(&self, host: &str, full: &str, path: &str, f: FileView) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}|{path}");
        m.files.retain(|(x, _)| *x != k);
        m.files.push((k, f));
    }

    pub fn set_refs(&self, host: &str, full: &str, r: Refs) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}");
        m.refs.retain(|(x, _)| *x != k);
        m.refs.push((k, r));
    }

    /// The comments the next read of one issue or pull request answers.
    pub fn set_comments(&self, host: &str, full: &str, number: u64, rows: Vec<CommentRow>) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}|{number}");
        m.comments.retain(|(x, _)| *x != k);
        m.comments.push((k, rows));
    }

    /// F-SDK-9975: the picture that a README of `full` shows at `address`.
    pub fn set_readme_picture(&self, host: &str, full: &str, address: &str, img: crate::canvas::Image) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}|{address}");
        m.readme_pictures.retain(|(x, _)| *x != k);
        m.readme_pictures.push((k, img));
    }

    /// F-SDK-9975b: a picture at a web address that is given from the second ask on (the first one starts the fetch and says it is busy).
    pub fn set_readme_picture_late(&self, host: &str, full: &str, address: &str, img: crate::canvas::Image) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}|{address}");
        m.late_pictures.retain(|(x, _, _)| *x != k);
        m.late_pictures.push((k, img, 0));
    }

    pub fn set_issues(&self, host: &str, full: &str, pulls: bool, rows: Vec<IssueRow>) {
        let mut m = self.0.borrow_mut();
        let k = format!("{host}|{full}|{}", if pulls { "pulls" } else { "issues" });
        m.issues.retain(|(x, _)| *x != k);
        m.issues.push((k, rows));
    }

    /// The next `n` reads of a host answer `Loading` first.
    pub fn set_slow_reads(&self, n: u32) {
        self.0.borrow_mut().slow_reads = n;
    }

    /// The next `n` reads of the clones (list, status, log) answer `Loading` first.
    pub fn set_slow_local(&self, n: u32) {
        self.0.borrow_mut().slow_local = n;
    }

    /// The next `n` asks of a write ([`GitPort::run_load`]) answer `Loading` first; the write happens when the answer comes.
    pub fn set_slow_writes(&self, n: u32) {
        self.0.borrow_mut().slow_writes = n;
    }

    /// The next job runs for `n` asks of `job()` before it ends.
    pub fn set_job_slow(&self, n: u32) {
        self.0.borrow_mut().job_slow = n;
    }

    /// The next job stops at a host key the person must compare.
    pub fn ask_host_key(&self, a: HostAsk) {
        self.0.borrow_mut().host_key = Some(a);
    }

    /// The next job ends with this sentence.
    pub fn fail_job(&self, why: &str) {
        self.0.borrow_mut().job_fail = Some(why.into());
    }

    /// A made-up account with two hosts for the preview and the pictures.
    pub fn demo_hosts(&self) {
        let host = |id: &str, name: &str, kind: &str, h: &str, auth: &str, tested: Option<bool>, note: &str, b: bool| HostRow { id: id.into(), name: name.into(), kind: kind.into(), host: h.into(), auth: auth.into(), tested, test_note: note.into(), browsable: b };
        self.add_host(host("gh", "Work GitHub", "GitHub", "github.example.org", "token in the vault", Some(true), "Signed in as a member of the team.", true));
        self.add_host(host("gl", "Lab server", "GitLab", "git.lab.example.org", "token in the vault", Some(false), "The server did not answer.", true));
        self.add_host(host("ssh", "Backup box", "SSH", "backup.example.org", "SSH key", None, "", false));
        let repo = |n: &str, d: &str, upd: u64, stars: u64, private: bool| RepoRow { full_name: n.into(), description: d.into(), default_branch: "main".into(), private, updated: upd, stars: Some(stars), license: "Apache-2.0".into(), ..RepoRow::default() };
        self.set_host_repos("gh", vec![repo("team/website", "The public site", 1_791_300_000, 12, false), repo("team/tools", "Small tools", 1_791_200_000, 3, true), repo("team/notes", "", 1_790_000_000, 0, false), repo("team/gadget", "A new gadget", 1_789_000_000, 1, false)]);
        self.set_dir("gh", "team/website", "", vec![FileRow { name: "src".into(), path: "src".into(), dir: true, size: 0 }, FileRow { name: "README.md".into(), path: "README.md".into(), dir: false, size: 120 }, FileRow { name: "logo.png".into(), path: "logo.png".into(), dir: false, size: 9000 }]);
        self.set_dir("gh", "team/website", "src", vec![FileRow { name: "main.rs".into(), path: "src/main.rs".into(), dir: false, size: 40 }]);
        self.set_file("gh", "team/website", "README.md", FileView::Text(vec!["# Website".into(), "".into(), "The public site of the team.".into()]));
        self.set_file("gh", "team/website", "src/main.rs", FileView::Text(vec!["fn main() {}".into()]));
        self.set_file("gh", "team/website", "logo.png", FileView::Binary { what: "a picture".into(), size: 9000 });
        self.set_refs("gh", "team/website", Refs { branches: vec![RefRow { name: "main".into(), sha: "a".repeat(40), subject: "Fix the header".into(), default: true, when: 1_791_300_000 }, RefRow { name: "feature/search".into(), sha: "b".repeat(40), subject: "Add search".into(), default: false, when: 1_791_100_000 }], tags: vec![RefRow { name: "v1.0".into(), sha: "c".repeat(40), subject: "First release".into(), default: false, when: 1_790_000_000 }] });
        let issue = |n: u64, t: &str, st: &str, pr: bool| IssueRow { number: n, title: t.into(), state: st.into(), author: "Amy".into(), when: 1_791_000_000, labels: vec!["bug".into()], body: format!("Details of {t}."), pr, comments: 2 };
        self.set_issues("gh", "team/website", false, vec![issue(7, "The header jumps", "open", false), issue(3, "Dark mode", "closed", false)]);
        self.set_issues("gh", "team/website", true, vec![issue(9, "Fix the header", "open", true)]);
    }

    /// The fake's vault: the host has an SSH key the person chose.
    pub fn set_ssh_key(&self, host: &str) {
        self.0.borrow_mut().ssh_keys.push(host.to_ascii_lowercase());
    }

    /// Add a clone (its id is its name).
    pub fn add_clone(&self, name: &str, remote: &str, working: Working) -> String {
        let info = CloneInfo { id: name.into(), name: name.into(), remote: remote.into(), branch: working.branch.clone() };
        self.0.borrow_mut().clones.push(MemClone { info: Some(info), working, ..MemClone::default() });
        name.into()
    }

    fn with_clone<R>(&self, id: &str, f: impl FnOnce(&mut MemClone) -> R) -> Option<R> {
        let mut m = self.0.borrow_mut();
        m.clones.iter_mut().find(|c| c.info.as_ref().is_some_and(|i| i.id == id)).map(f)
    }

    pub fn set_log(&self, id: &str, commits: Vec<Commit>) {
        self.with_clone(id, |c| c.commits = commits);
    }

    pub fn set_change_diff(&self, id: &str, path: &str, unified: &str) {
        self.with_clone(id, |c| {
            c.change_diffs.retain(|(p, _)| p != path);
            c.change_diffs.push((path.into(), unified.into()));
        });
    }

    pub fn set_commit_diff(&self, id: &str, sha: &str, unified: &str) {
        self.with_clone(id, |c| {
            c.commit_diffs.retain(|(s, _)| s != sha);
            c.commit_diffs.push((sha.into(), unified.into()));
        });
    }

    pub fn set_working(&self, id: &str, w: Working) {
        self.with_clone(id, |c| c.working = w);
    }

    /// Every call that answers with this sentence (once), as a port that cannot read does.
    pub fn fail_next(&self, why: &str) {
        self.0.borrow_mut().fail = Some(why.into());
    }

    /// Every ask the app made, as `clones`, `working <id>`, `log <id> <skip>`, `commit <id> <sha>`, `change <id> <path>`, `plan <verb> <id>` and `run <verb> <id>`.
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    fn slow_local(&self) -> bool {
        let mut m = self.0.borrow_mut();
        if m.slow_local > 0 {
            m.slow_local -= 1;
            m.asked.push("reading".into());
            return true;
        }
        false
    }

    fn slow_host(&self) -> bool {
        let mut m = self.0.borrow_mut();
        if m.slow_reads > 0 {
            m.slow_reads -= 1;
            return true;
        }
        false
    }

    /// The card of a net job against the clone (what the shell's port also says: the same rules in words).
    fn net_plan(&self, id: &str, op: &NetOp) -> Result<GitPlan, String> {
        if let NetOp::CloneAddress(a) = op {
            let p = fake_plan(&self.0.borrow(), a)?;
            if !p.key_ok {
                return Err(p.key);
            }
            return Ok(GitPlan { title: "Clone from this address?".into(), lines: p.lines, confirm: "Clone".into() });
        }
        if let NetOp::Clone { host, full, submodules } = op {
            let m = self.0.borrow();
            let h = m.hosts.iter().find(|h| h.id == *host).ok_or("There is no such connection.")?;
            if !h.browsable {
                return Err(format!("{} has no API to list repositories: clone from its address in the usual Git screen.", h.name));
            }
            let name = full.rsplit('/').next().unwrap_or(full);
            let mut lines = vec![format!("{full} from {} ({}, {})", h.name, h.kind, h.host), format!("Copied into Repositories/{name} on this computer."), format!("Signs in with: {}", h.auth)];
            if *submodules {
                lines.push("Its submodules are copied too: each one is another address the clone reaches.".into());
            }
            lines.push("The files come to this computer; nothing on the host changes.".into());
            return Ok(GitPlan { title: "Clone this repository?".into(), lines, confirm: "Clone".into() });
        }
        let (info, w) = self.with_clone(id, |c| (c.info.clone(), Self::seen(c))).ok_or_else(|| NO_CLONE.to_string())?;
        let info = info.ok_or_else(|| NO_CLONE.to_string())?;
        if info.remote.is_empty() {
            return Err(format!("{} has no origin to {}.", info.name, if matches!(op, NetOp::Push) { "push to" } else { "fetch from" }));
        }
        net_card(&info, &w, op)
    }

    /// What a job that ended well did to the in-memory world; the sentence it says.
    fn finish(&self, p: &Pending) -> String {
        match &p.op {
            NetOp::Fetch => format!("Fetched {}.", p.id),
            NetOp::Pull => {
                self.with_clone(&p.id, |c| c.working.behind = 0);
                format!("Pulled {}.", p.id)
            }
            NetOp::Push => {
                self.with_clone(&p.id, |c| {
                    c.working.ahead = 0;
                    if c.working.upstream.is_empty() {
                        c.working.upstream = format!("origin/{}", c.working.branch);
                    }
                });
                format!("Pushed {}.", p.id)
            }
            NetOp::Clone { full, .. } => {
                let name = full.rsplit('/').next().unwrap_or(full).to_string();
                let remote = format!("https://git.example.org/{full}.git");
                self.add_clone(&name, &remote, Working { branch: "main".into(), ..Working::default() });
                format!("Cloned {full} into Repositories/{name}.")
            }
            NetOp::CloneAddress(a) => {
                let p = fake_plan(&self.0.borrow(), a).unwrap_or_default();
                let branch = if a.branch.trim().is_empty() { "main".to_string() } else { a.branch.trim().to_string() };
                self.add_clone(&p.folder, a.url.trim(), Working { branch, ..Working::default() });
                format!("Cloned {} into Repositories/{}.", a.url.trim(), p.folder)
            }
        }
    }

    fn enter(&self, what: String) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(what);
        match m.fail.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

const NO_CLONE: &str = "That repository is not on this computer any more.";

impl GitPort for MemGit {
    fn clones(&mut self) -> Result<Vec<CloneInfo>, String> {
        self.enter("clones".into())?;
        let mut v: Vec<CloneInfo> = self.0.borrow().clones.iter().filter_map(|c| c.info.clone()).collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(v)
    }

    fn working(&mut self, id: &str) -> Result<Working, String> {
        self.enter(format!("working {id}"))?;
        self.with_clone(id, |c| Self::seen(c)).ok_or_else(|| NO_CLONE.to_string())
    }

    fn log(&mut self, id: &str, skip: usize, n: usize) -> Result<(Vec<Commit>, bool), String> {
        self.enter(format!("log {id} {skip}"))?;
        self.with_clone(id, |c| {
            let page: Vec<Commit> = c.commits.iter().skip(skip).take(n).cloned().collect();
            (page, c.commits.len() > skip + n)
        })
        .ok_or_else(|| NO_CLONE.to_string())
    }

    fn commit_diff(&mut self, id: &str, sha: &str) -> Result<Diff, String> {
        self.enter(format!("commit {id} {sha}"))?;
        let text = self.with_clone(id, |c| c.commit_diffs.iter().find(|(s, _)| s == sha).map(|(_, t)| t.clone())).ok_or_else(|| NO_CLONE.to_string())?;
        Ok(parse_unified(&text.unwrap_or_default()))
    }

    fn change_diff(&mut self, id: &str, path: &str) -> Result<Diff, String> {
        self.enter(format!("change {id} {path}"))?;
        let text = self.with_clone(id, |c| c.change_diffs.iter().find(|(p, _)| p == path).map(|(_, t)| t.clone())).ok_or_else(|| NO_CLONE.to_string())?;
        Ok(parse_unified(&text.unwrap_or_default()))
    }

    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.into());
    }

    fn copilot_tasks(&mut self) -> Vec<CopilotItem> {
        self.0.borrow().copilot.iter().map(|(i, _)| i.clone()).collect()
    }

    fn copilot_diff(&mut self, task: &str) -> Result<Diff, String> {
        self.enter(format!("copilot-diff {task}"))?;
        let raw = self.0.borrow().copilot.iter().find(|(i, _)| i.task == task).map(|(_, d)| d.clone()).ok_or(NO_COPILOT)?;
        Ok(parse_unified(&raw))
    }

    fn copilot_plan(&mut self, id: &str, task: &str) -> Result<GitPlan, String> {
        self.enter(format!("copilot-plan {id} {task}"))?;
        let item = self.0.borrow().copilot.iter().find(|(i, _)| i.task == task).map(|(i, _)| i.clone()).ok_or(NO_COPILOT)?;
        Ok(GitPlan { title: "Apply Copilot's change to a new branch?".into(), lines: vec![format!("{} (+{} -{}, checks: {}).", item.label(), item.additions, item.deletions, item.ci), format!("It goes onto a new local branch copilot/pr-{} built from where this clone is now.", item.number), "Your current branch and files are not touched; nothing is pushed anywhere.".into()], confirm: "Apply to a new branch".into() })
    }

    fn copilot_apply(&mut self, id: &str, task: &str) -> Result<String, String> {
        self.enter(format!("copilot-apply {id} {task}"))?;
        let n = self.0.borrow().copilot.iter().find(|(i, _)| i.task == task).map(|(i, _)| i.number).ok_or(NO_COPILOT)?;
        Ok(format!("Applied mirror pull request #{n} onto the new local branch copilot/pr-{n}; nothing was pushed anywhere."))
    }

    fn branches(&mut self, id: &str) -> Result<Vec<BranchRow>, String> {
        self.enter(format!("branches {id}"))?;
        self.with_clone(id, |c| c.branches.clone()).ok_or_else(|| NO_CLONE.to_string())
    }

    fn unstaged_diff(&mut self, id: &str, path: &str) -> Result<Diff, String> {
        self.enter(format!("unstaged {id} {path}"))?;
        let t = self.with_clone(id, |c| c.unstaged.iter().find(|(p, _)| p == path).map(|(_, t)| t.clone())).ok_or_else(|| NO_CLONE.to_string())?;
        Ok(parse_unified(&t.unwrap_or_default()))
    }

    fn clones_load(&mut self) -> Load<Vec<CloneInfo>> {
        if self.slow_local() {
            return Load::Loading;
        }
        match self.clones() {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }

    fn working_load(&mut self, id: &str) -> Load<Working> {
        if self.slow_local() {
            return Load::Loading;
        }
        match self.working(id) {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }

    fn log_load(&mut self, id: &str, skip: usize, n: usize) -> Load<(Vec<Commit>, bool)> {
        if self.slow_local() {
            return Load::Loading;
        }
        match self.log(id, skip, n) {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }

    fn cancel_reads(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("cancel reads".into());
        m.slow_local = 0;
        m.slow_writes = 0;
    }

    fn run_load(&mut self, id: &str, op: &GitOp) -> Load<String> {
        {
            let mut m = self.0.borrow_mut();
            if m.slow_writes > 0 {
                m.slow_writes -= 1;
                m.asked.push("writing".into());
                return Load::Loading;
            }
        }
        match self.run(id, op) {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        }
    }

    fn plan_net(&mut self, id: &str, op: &NetOp) -> Result<GitPlan, String> {
        self.enter(format!("plan-net {} {id}", op.verb()))?;
        self.net_plan(id, op)
    }

    fn address_plan(&mut self, ask: &AddressAsk) -> Result<AddressPlan, String> {
        self.enter(format!("address-plan {}", ask.url.trim()))?;
        let m = self.0.borrow();
        fake_plan(&m, ask)
    }

    fn open_as_workspace(&mut self, folder: &str) -> Result<String, String> {
        self.enter(format!("workspace {folder}"))?;
        let mut m = self.0.borrow_mut();
        let known = m.clones.iter().any(|c| c.info.as_ref().is_some_and(|i| i.name == folder));
        if !known {
            return Err(NO_CLONE.to_string());
        }
        if m.workspaces.iter().any(|w| w == folder) {
            return Ok(format!("{folder} is already an AI IDE workspace."));
        }
        m.workspaces.push(folder.to_string());
        Ok(format!("{folder} is an AI IDE workspace now."))
    }

    fn start_net(&mut self, id: &str, op: &NetOp) -> Result<(), String> {
        self.enter(format!("start-net {} {id}{}", op.verb(), if matches!(op, NetOp::Clone { submodules: true, .. } | NetOp::CloneAddress(AddressAsk { submodules: true, .. })) { " submodules" } else { "" }))?;
        let plan = self.net_plan(id, op)?;
        let mut m = self.0.borrow_mut();
        if matches!(m.job, Some(JobState::Running { .. } | JobState::HostKey(_))) {
            return Err("Something is still running here; wait for it to finish.".into());
        }
        m.job_ticks = m.job_slow;
        m.job_slow = 0;
        m.pending = Some(Pending { id: id.into(), op: op.clone() });
        let first = m.host_key.take();
        m.job = Some(match first {
            Some(a) => JobState::HostKey(a),
            None => JobState::Running { title: plan.title, lines: vec![format!("{} started", op.verb())] },
        });
        Ok(())
    }

    fn job(&mut self) -> JobState {
        let mut m = self.0.borrow_mut();
        m.asked.push("job".into());
        match m.job.clone() {
            None => JobState::Idle,
            Some(JobState::Running { title, mut lines }) => {
                if m.job_ticks > 0 {
                    m.job_ticks -= 1;
                    lines.push("working".into());
                    m.job = Some(JobState::Running { title: title.clone(), lines: lines.clone() });
                    return JobState::Running { title, lines };
                }
                let p = m.pending.take();
                let result = match m.job_fail.take() {
                    Some(why) => Err(why),
                    None => Ok(match p {
                        Some(p) => {
                            drop(m);
                            let done = self.finish(&p);
                            m = self.0.borrow_mut();
                            done
                        }
                        None => "Done.".into(),
                    }),
                };
                let st = JobState::Done { title, result };
                m.job = Some(st.clone());
                st
            }
            Some(other) => other,
        }
    }

    fn decide_host(&mut self, trust: bool) {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("decide {}", if trust { "trust" } else { "refuse" }));
        if let Some(JobState::HostKey(a)) = m.job.clone() {
            if trust {
                m.trusted.push(a.host.clone());
                m.job = Some(JobState::Running { title: "Running".into(), lines: vec![format!("{} trusted", a.host)] });
            } else {
                m.pending = None;
                m.job = Some(JobState::Done { title: "Stopped".into(), result: Err(format!("You did not trust {}: nothing was sent.", a.host)) });
            }
        }
    }

    fn cancel_job(&mut self) -> String {
        let mut m = self.0.borrow_mut();
        m.asked.push("cancel job".into());
        m.pending = None;
        m.job = None;
        "You stopped waiting. What git had already started may finish in the background.".into()
    }

    fn hosts(&mut self) -> Vec<HostRow> {
        let mut m = self.0.borrow_mut();
        m.asked.push("hosts".into());
        m.hosts.clone()
    }

    fn host_repos(&mut self, host: &str, page: usize) -> Load<RepoPage> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("repos {host} {page}"));
        if !m.hosts.iter().any(|h| h.id == host) {
            return Load::Failed("There is no such connection.".into());
        }
        if let Some(why) = m.fail.take() {
            return Load::Failed(why);
        }
        let all = m.repos.iter().find(|(h, _)| h == host).map(|(_, r)| r.clone()).unwrap_or_default();
        let from = (page.max(1) - 1) * MEM_REPO_PAGE;
        Load::Ready(RepoPage { rows: all.iter().skip(from).take(MEM_REPO_PAGE).cloned().collect(), more: all.len() > from + MEM_REPO_PAGE })
    }

    fn repo_dir(&mut self, host: &str, full: &str, rf: &str, path: &str) -> Load<Vec<FileRow>> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("dir {host} {full} {rf} {path}"));
        match m.dirs.iter().find(|(k, _)| *k == format!("{host}|{full}|{path}")) {
            Some((_, v)) => Load::Ready(v.clone()),
            None => Load::Failed("The host does not have that (404): the repository, branch or file may have been renamed or removed, or the token cannot see it.".into()),
        }
    }

    fn repo_file(&mut self, host: &str, full: &str, rf: &str, path: &str, _size: u64) -> Load<FileView> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("file {host} {full} {rf} {path}"));
        match m.files.iter().find(|(k, _)| *k == format!("{host}|{full}|{path}")) {
            Some((_, v)) => Load::Ready(v.clone()),
            None => Load::Failed("The host does not have that (404): the repository, branch or file may have been renamed or removed, or the token cannot see it.".into()),
        }
    }

    fn repo_refs(&mut self, host: &str, full: &str) -> Load<Refs> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("refs {host} {full}"));
        Load::Ready(m.refs.iter().find(|(k, _)| *k == format!("{host}|{full}")).map(|(_, r)| r.clone()).unwrap_or_default())
    }

    fn repo_issues(&mut self, host: &str, full: &str, pulls: bool) -> Load<Vec<IssueRow>> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("{} {host} {full}", if pulls { "pulls" } else { "issues" }));
        Load::Ready(m.issues.iter().find(|(k, _)| *k == format!("{host}|{full}|{}", if pulls { "pulls" } else { "issues" })).map(|(_, r)| r.iter().take(ISSUE_PAGE).cloned().collect()).unwrap_or_default())
    }

    fn repo_issues_more(&mut self, host: &str, full: &str, pulls: bool, page: usize) -> Load<Vec<IssueRow>> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        let what = if pulls { "pulls" } else { "issues" };
        m.asked.push(format!("{what}-page {host} {full} {page}"));
        if let Some(why) = m.fail.take() {
            return Load::Failed(why);
        }
        let from = (page.max(1) - 1) * ISSUE_PAGE;
        Load::Ready(m.issues.iter().find(|(k, _)| *k == format!("{host}|{full}|{what}")).map(|(_, r)| r.iter().skip(from).take(ISSUE_PAGE).cloned().collect()).unwrap_or_default())
    }

    fn repo_issue_comments(&mut self, host: &str, full: &str, number: u64) -> Load<Vec<CommentRow>> {
        if self.slow_host() {
            return Load::Loading;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("comments {host} {full} #{number}"));
        Load::Ready(m.comments.iter().find(|(k, _)| *k == format!("{host}|{full}|{number}")).map(|(_, r)| r.clone()).unwrap_or_default())
    }

    fn readme_picture(&mut self, host: &str, full: &str, readme: &str, address: &str) -> Option<crate::canvas::Image> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("picture {host} {full} {readme} {address}"));
        let key = format!("{host}|{full}|{address}");
        if let Some((_, i)) = m.readme_pictures.iter().find(|(k, _)| *k == key) {
            return Some(i.clone());
        }
        let late = m.late_pictures.iter_mut().find(|(k, _, _)| *k == key)?;
        late.2 += 1;
        (late.2 >= 2).then(|| late.1.clone())
    }

    fn readme_picture_busy(&mut self, address: &str) -> bool {
        self.0.borrow().late_pictures.iter().any(|(k, _, n)| k.ends_with(&format!("|{address}")) && *n < 2)
    }

    fn plan(&mut self, id: &str, op: &GitOp) -> Result<GitPlan, String> {
        self.enter(format!("plan {} {id}", op.verb()))?;
        let w = self.with_clone(id, |c| Self::seen(c)).ok_or_else(|| NO_CLONE.to_string())?;
        plan_for(&w, op)
    }

    fn run(&mut self, id: &str, op: &GitOp) -> Result<String, String> {
        self.enter(format!("run {} {id}", op.verb()))?;
        let w = self.with_clone(id, |c| Self::seen(c)).ok_or_else(|| NO_CLONE.to_string())?;
        plan_for(&w, op)?;
        if let GitOp::StageHunks { path, hunks } = op {
            let raw = self.with_clone(id, |c| c.unstaged.iter().find(|(p, _)| p == path).map(|(_, t)| t.clone())).flatten();
            if let Some(t) = raw {
                hunk_patch(&t, hunks)?;
            }
        }
        let done = self.with_clone(id, |c| match op {
            GitOp::Stage(paths) | GitOp::Unstage(paths) => {
                let stage = matches!(op, GitOp::Stage(_));
                for ch in c.working.changes.iter_mut().filter(|ch| paths.contains(&ch.path)) {
                    flip(ch, stage);
                }
                format!("{} {}.", if stage { "Staged" } else { "Unstaged" }, files_word(paths.len()))
            }
            GitOp::StageAll => {
                let mut n = 0;
                for ch in c.working.changes.iter_mut().filter(|ch| ch.unstaged) {
                    flip(ch, true);
                    n += 1;
                }
                format!("Staged {}.", files_word(n))
            }
            GitOp::Commit(msg) | GitOp::CommitSigned(msg) => {
                let sha = format!("def{:037x}", c.commits.len());
                let message = if matches!(op, GitOp::CommitSigned(_)) { format!("{}\n\nSigned-off-by: You <you@example.org>", msg.trim()) } else { msg.trim().to_string() };
                c.commits.insert(0, Commit { sha: sha.clone(), author: "You".into(), when: c.commits.first().map_or(1_791_335_444, |k| k.when + 3600), message });
                Self::committed(c);
                c.working.ahead += 1;
                format!("Committed {} on {}.", &sha[..7], c.working.branch)
            }
            GitOp::Amend { message, signoff } => {
                let old = c.commits.first().cloned().unwrap_or_default();
                let sha = format!("fed{:037x}", c.commits.len());
                let mut text = message.as_deref().map(str::trim).filter(|m| !m.is_empty()).map_or(old.message.clone(), String::from);
                if *signoff {
                    text = format!("{text}\n\nSigned-off-by: You <you@example.org>");
                }
                if !c.commits.is_empty() {
                    c.commits.remove(0);
                }
                c.commits.insert(0, Commit { sha: sha.clone(), author: old.author, when: old.when, message: text });
                Self::committed(c);
                format!("Amended: the last commit is now {} on {}.", &sha[..7], c.working.branch)
            }
            GitOp::CreateBranch(name) => {
                for b in &mut c.branches {
                    b.current = false;
                }
                c.branches.push(BranchRow { name: name.clone(), current: true, sha: c.commits.first().map(|k| k.sha.clone()).unwrap_or_default(), subject: c.commits.first().map(Commit::subject).unwrap_or_default(), ..BranchRow::default() });
                c.working.branches.push(name.clone());
                c.working.branch = name.clone();
                c.working.upstream.clear();
                c.working.ahead = 0;
                c.working.behind = 0;
                if let Some(i) = c.info.as_mut() {
                    i.branch = name.clone();
                }
                format!("Created {name} and switched to it.")
            }
            GitOp::SwitchBranch(name) => {
                for b in &mut c.branches {
                    b.current = b.name == *name;
                }
                c.working.branch = name.clone();
                c.working.upstream.clear();
                c.working.ahead = 0;
                c.working.behind = 0;
                if let Some(i) = c.info.as_mut() {
                    i.branch = name.clone();
                }
                format!("Switched to {name}.")
            }
            GitOp::StageHunks { path, hunks } => {
                let n = hunks.len();
                for ch in c.working.changes.iter_mut().filter(|ch| ch.path == *path) {
                    ch.staged = true;
                }
                format!("Staged {n} part{} of {path}.", if n == 1 { "" } else { "s" })
            }
        });
        done.ok_or_else(|| NO_CLONE.to_string())
    }
}

/// The card of a fetch, a pull or a push of a clone: one rule for the in-memory port and the shell's.
pub fn net_card(info: &CloneInfo, w: &Working, op: &NetOp) -> Result<GitPlan, String> {
    let dirty = !w.clean();
    match op {
        NetOp::Fetch => Ok(GitPlan { title: format!("Fetch {}?", info.name), lines: vec![format!("Ask {} what is new.", info.remote), "Nothing in the working copy changes; the new commits arrive as remote branches.".into()], confirm: "Fetch".into() }),
        NetOp::Pull => {
            if w.branch.is_empty() {
                return Err("No branch is checked out: switch to a branch before you pull.".into());
            }
            let mut lines = vec![format!("Bring the new commits of {} into {}.", if w.upstream.is_empty() { "origin" } else { w.upstream.as_str() }, w.branch)];
            if dirty {
                lines.push(format!("{} changed here are not committed.", files_word(w.changes.len() + w.more)));
            }
            lines.push("Fast-forward only: it never merges and never rebases. Git stops by itself when a changed file would be overwritten, and says which.".into());
            Ok(GitPlan { title: if dirty { "Pull over local changes?".into() } else { format!("Pull {}?", info.name) }, lines, confirm: if dirty { "Pull, fast-forward only".into() } else { "Pull".into() } })
        }
        NetOp::Push => {
            if w.branch.is_empty() {
                return Err("Check out a branch first: a detached HEAD cannot be pushed.".into());
            }
            if !w.upstream.is_empty() && w.ahead == 0 {
                return Err(format!("Nothing to push: {} is up to date with {}.", w.branch, w.upstream));
            }
            let mut lines = vec![format!("Branch {} of {} goes to {}", w.branch, info.name, info.remote)];
            if w.upstream.is_empty() {
                lines.push("The branch is new on the host (no upstream yet).".into());
            } else {
                lines.push(format!("{} commit(s) ahead, {} behind {}.", w.ahead, w.behind, w.upstream));
            }
            if dirty {
                lines.push("Changes that are not committed stay here and are not sent.".into());
            }
            lines.push("Nothing is forced and nothing is deleted on the host: a push that is not a fast-forward is refused by git.".into());
            Ok(GitPlan { title: "Push to the host?".into(), lines, confirm: "Push".into() })
        }
        NetOp::Clone { .. } | NetOp::CloneAddress(_) => Err("A clone is planned against a connection or an address, not a clone.".into()),
    }
}

/// What staging or unstaging does to one entry of the status in the fake.
fn flip(ch: &mut Change, stage: bool) {
    if stage {
        ch.staged = true;
        ch.unstaged = false;
        if ch.kind == ChangeKind::Untracked {
            ch.kind = ChangeKind::Added;
        }
    } else {
        ch.staged = false;
        ch.unstaged = true;
        if ch.kind == ChangeKind::Added {
            ch.kind = ChangeKind::Untracked;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unified_diff_is_read_into_files_with_counts_and_kinds() {
        let d = parse_unified("diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\ndiff --git a/b.bin b/b.bin\nnew file mode 100644\nBinary files /dev/null and b/b.bin differ\n");
        assert_eq!(d.files.len(), 2);
        let a = &d.files[0];
        assert_eq!((a.name.as_str(), a.status, a.added, a.removed), ("a.txt", 'M', 1, 1));
        assert!(a.lines.iter().any(|l| l.kind == LineKind::Hunk) && a.lines.iter().any(|l| l.kind == LineKind::Ctx && l.text == " keep"));
        // the `---` and `+++` lines before the first hunk are not counted as changes
        assert_eq!(a.lines.iter().filter(|l| l.kind == LineKind::Meta).count(), 4);
        let b = &d.files[1];
        assert!(b.binary && b.status == 'A' && b.added == 0);
        assert_eq!(parse_unified("").files.len(), 0);
    }

    #[test]
    fn the_time_and_the_words_of_a_commit() {
        assert_eq!(fmt_time(0), "1970-01-01 00:00");
        assert_eq!(fmt_time(1_791_335_444), "2026-10-07 01:10");
        let c = Commit { sha: "0123456789abcdef".into(), message: "First line\n\nrest".into(), ..Commit::default() };
        assert_eq!((c.short().as_str(), c.subject().as_str()), ("0123456", "First line"));
        assert_eq!(ChangeKind::Untracked.letter(), '?');
    }

    #[test]
    fn the_fake_pages_the_log_records_asks_and_fails_once_when_told_to() {
        let m = MemGit::demo();
        let mut p = m.clone();
        let (page, more) = p.log("website", 0, LOG_PAGE).unwrap();
        assert_eq!((page.len(), more), (50, true));
        let (page, more) = p.log("website", 50, LOG_PAGE).unwrap();
        assert_eq!((page.len(), more), (10, false));
        m.fail_next("git is not on this system");
        assert_eq!(p.clones().unwrap_err(), "git is not on this system");
        assert!(p.clones().is_ok(), "a failure is once");
        assert_eq!(p.working("nope").unwrap_err(), NO_CLONE);
        assert_eq!(m.asked(), vec!["log website 0", "log website 50", "clones", "clones", "working nope"]);
    }

    #[test]
    fn a_plan_is_the_card_or_a_sentence_and_the_fake_runs_only_what_was_planned() {
        let m = MemGit::demo();
        let mut p = m.clone();
        assert_eq!(p.plan("website", &GitOp::Stage(vec!["src/lib.rs".into()])).unwrap_err(), "src/lib.rs is already staged.");
        assert!(p.plan("website", &GitOp::Stage(vec!["nope".into()])).unwrap_err().contains("not a changed file"));
        assert_eq!(p.plan("website", &GitOp::Unstage(vec![])).unwrap_err(), "Choose a file first.");
        let card = p.plan("website", &GitOp::Stage(vec!["src/main.rs".into(), "docs/notes.md".into()])).unwrap();
        assert_eq!((card.title.as_str(), card.confirm.as_str()), ("Stage 2 files", "Stage"));
        assert!(card.text().contains("M  src/main.rs") && card.text().contains("?  docs/notes.md"));
        // a plan changes nothing
        assert_eq!(p.working("website").unwrap().changes.iter().filter(|c| c.staged).count(), 2);
        assert_eq!(p.run("website", &GitOp::Stage(vec!["src/main.rs".into(), "docs/notes.md".into()])).unwrap(), "Staged 2 files.");
        let w = p.working("website").unwrap();
        assert!(w.changes.iter().all(|c| c.staged && !c.unstaged));
        assert_eq!(w.changes.iter().find(|c| c.path == "docs/notes.md").unwrap().kind, ChangeKind::Added);
        assert_eq!(p.plan("website", &GitOp::StageAll).unwrap_err(), "Nothing to stage: every change is staged already.");
        assert_eq!(p.plan("website", &GitOp::Commit("  ".into())).unwrap_err(), "Write a message for the commit first.");
        let card = p.plan("website", &GitOp::Commit("Fix the thing\n\nbecause".into())).unwrap();
        assert!(card.text().contains("Commit 4 files on main") && card.text().contains("Message: Fix the thing") && card.text().contains("Nothing is pushed"));
        assert_eq!(p.run("website", &GitOp::Commit("Fix the thing".into())).unwrap(), "Committed def0000 on main.");
        let w = p.working("website").unwrap();
        assert!(w.clean() && w.ahead == 3);
        assert_eq!(p.log("website", 0, 1).unwrap().0[0].subject(), "Fix the thing");
        assert_eq!(p.plan("website", &GitOp::Commit("again".into())).unwrap_err(), "Nothing is staged: stage the files to commit first.");
        assert_eq!(m.asked().iter().filter(|a| a.starts_with("run ")).count(), 2);
    }

    #[test]
    fn the_default_port_cannot_write_and_says_so() {
        struct Reader;
        impl GitPort for Reader {
            fn clones(&mut self) -> Result<Vec<CloneInfo>, String> {
                Ok(vec![])
            }
            fn working(&mut self, _: &str) -> Result<Working, String> {
                Ok(Working::default())
            }
            fn log(&mut self, _: &str, _: usize, _: usize) -> Result<(Vec<Commit>, bool), String> {
                Ok((vec![], false))
            }
            fn commit_diff(&mut self, _: &str, _: &str) -> Result<Diff, String> {
                Ok(Diff::default())
            }
            fn change_diff(&mut self, _: &str, _: &str) -> Result<Diff, String> {
                Ok(Diff::default())
            }
            fn copy(&mut self, _: &str) {}
        }
        let mut r = Reader;
        assert!(r.plan("x", &GitOp::StageAll).unwrap_err().contains("does not change repositories"));
        assert!(r.run("x", &GitOp::StageAll).is_err());
    }

    #[test]
    fn a_long_plan_lists_the_first_files_and_counts_the_rest_and_odd_messages_are_refused() {
        let w = Working { branch: "main".into(), changes: (0..20).map(|i| Change { path: format!("f{i}"), kind: ChangeKind::Modified, staged: true, unstaged: false }).collect(), ..Working::default() };
        let c = plan_for(&w, &GitOp::Commit("x".into())).unwrap();
        assert!(c.text().contains("and 8 more") && !c.text().contains("f12"));
        assert!(plan_for(&w, &GitOp::Commit("a\u{7}b".into())).is_err() && plan_for(&w, &GitOp::Commit("x".repeat(MESSAGE_MAX + 1))).is_err());
        let detached = Working { branch: String::new(), ..w };
        assert!(plan_for(&detached, &GitOp::Commit("x".into())).unwrap_err().contains("No branch"));
    }

    #[test]
    fn a_branch_name_is_checked_the_way_git_checks_it() {
        for ok in ["fix", "feature/search", "v1.2", "a-b_c", "user/x/y"] {
            assert!(branch_name_ok(ok), "{ok}");
        }
        for bad in ["", "-x", "/x", ".x", "x.", "x/", "x.lock", "a..b", "a//b", "a@{b", "@", "a b", "a~b", "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b", "a/.b", "a\tb", "a;b", "a`b"] {
            assert!(!branch_name_ok(bad), "{bad:?}");
        }
    }

    const TWO: &str = "diff --git a/f.rs b/f.rs\nindex 1..2 100644\n--- a/f.rs\n+++ b/f.rs\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n@@ -9,2 +9,3 @@\n x\n+y\n z\n";

    #[test]
    fn the_chosen_hunks_of_a_one_file_diff_make_a_patch_with_the_header_and_nothing_else() {
        let (head, hunks) = split_hunks(TWO).unwrap();
        assert_eq!((head.len(), hunks.len()), (4, 2));
        let p = hunk_patch(TWO, &[1]).unwrap();
        assert!(p.starts_with("diff --git a/f.rs b/f.rs\n") && p.contains("@@ -9,2 +9,3 @@\n x\n+y\n z\n") && !p.contains("-b") && p.ends_with("z\n"), "{p}");
        let both = hunk_patch(TWO, &[1, 0, 1]).unwrap();
        assert_eq!(both, TWO, "an order and a repeat do not change the patch");
        assert!(hunk_patch(TWO, &[]).unwrap_err().contains("at least one"));
        assert!(hunk_patch(TWO, &[2]).unwrap_err().contains("Part 3 does not exist: the file has 2"));
        assert!(hunk_patch("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-x\n+y\n", &[0]).is_err(), "two files are not one");
        assert!(split_hunks("diff --git a/a b/a\nnew file mode 100644\n").is_none() && split_hunks("").is_none());
    }

    #[test]
    fn the_cards_of_the_branch_the_amend_and_the_parts_say_what_happens_and_refuse_in_words() {
        let mut w = Working { branch: "main".into(), upstream: "origin/main".into(), ahead: 1, branches: vec!["main".into(), "dev".into()], last: Some(Commit { sha: "abcdef0123".into(), message: "Fix it".into(), ..Commit::default() }), ..Working::default() };
        w.changes = vec![Change { path: "a.rs".into(), kind: ChangeKind::Modified, staged: true, unstaged: true }, Change { path: "n.txt".into(), kind: ChangeKind::Untracked, staged: false, unstaged: true }];
        // a new branch
        let c = plan_for(&w, &GitOp::CreateBranch("fix/x".into())).unwrap();
        assert!(c.text().contains("Make branch fix/x from main") && c.text().contains("2 files come along unchanged"), "{}", c.text());
        assert!(plan_for(&w, &GitOp::CreateBranch("dev".into())).unwrap_err().contains("already"));
        assert!(plan_for(&w, &GitOp::CreateBranch("a b".into())).unwrap_err().contains("not a name git takes"));
        assert!(plan_for(&Working { branch: String::new(), ..w.clone() }, &GitOp::CreateBranch("x".into())).unwrap_err().contains("No branch"));
        // a switch
        let c = plan_for(&w, &GitOp::SwitchBranch("dev".into())).unwrap();
        assert!(c.text().contains("Switch from main to dev") && c.text().contains("it stops and nothing changes"), "{}", c.text());
        assert!(plan_for(&w, &GitOp::SwitchBranch("main".into())).unwrap_err().contains("already"));
        assert!(plan_for(&w, &GitOp::SwitchBranch("nope".into())).unwrap_err().contains("no local branch"));
        assert!(plan_for(&Working::default(), &GitOp::SwitchBranch("x".into())).unwrap_err().contains("could not be read"));
        // an amend: only before the commit was pushed
        let c = plan_for(&w, &GitOp::Amend { message: None, signoff: false }).unwrap();
        assert!(c.text().contains("Replace the last commit abcdef0 \"Fix it\" on main") && c.text().contains("1 file join it") && c.text().contains("The message stays"), "{}", c.text());
        let c = plan_for(&w, &GitOp::Amend { message: Some("New".into()), signoff: true }).unwrap();
        assert!(c.text().contains("New message: New") && c.text().contains("Signed-off-by"));
        let pushed = Working { ahead: 0, ..w.clone() };
        assert!(plan_for(&pushed, &GitOp::Amend { message: None, signoff: false }).unwrap_err().contains("force-push"));
        let nothing = Working { changes: vec![], ..w.clone() };
        assert!(plan_for(&nothing, &GitOp::Amend { message: None, signoff: false }).unwrap_err().contains("Nothing to change"));
        assert!(plan_for(&nothing, &GitOp::Amend { message: Some("m".into()), signoff: false }).is_ok());
        assert!(plan_for(&Working { last: None, ..w.clone() }, &GitOp::Amend { message: None, signoff: false }).unwrap_err().contains("no commit"));
        // parts
        let c = plan_for(&w, &GitOp::StageHunks { path: "a.rs".into(), hunks: vec![1, 0, 1] }).unwrap();
        assert!(c.text().contains("Stage 2 parts of a.rs") && c.text().contains("part 1, part 2") && c.text().contains("rest of the file stays unstaged"), "{}", c.text());
        assert!(plan_for(&w, &GitOp::StageHunks { path: "n.txt".into(), hunks: vec![0] }).unwrap_err().contains("stage the whole file"));
        assert!(plan_for(&w, &GitOp::StageHunks { path: "a.rs".into(), hunks: vec![] }).unwrap_err().contains("at least one"));
        assert!(plan_for(&w, &GitOp::StageHunks { path: "zz".into(), hunks: vec![0] }).unwrap_err().contains("not a changed file"));
        // a signed commit says so
        let c = plan_for(&w, &GitOp::CommitSigned("Fix\n\nbecause".into())).unwrap();
        assert!(c.text().contains("Message: Fix") && c.text().contains("Signed-off-by"), "{}", c.text());
    }

    #[test]
    fn the_fake_runs_a_branch_an_amend_and_chosen_parts_and_a_job_ends_with_what_it_did() {
        let m = MemGit::demo();
        let mut p = m.clone();
        assert_eq!(p.run("website", &GitOp::CreateBranch("fix/x".into())).unwrap(), "Created fix/x and switched to it.");
        let w = p.working("website").unwrap();
        assert_eq!((w.branch.as_str(), w.upstream.as_str(), w.ahead), ("fix/x", "", 0));
        assert!(w.branches.contains(&"fix/x".to_string()));
        assert!(p.branches("website").unwrap().iter().any(|b| b.name == "fix/x" && b.current) && !p.branches("website").unwrap().iter().any(|b| b.name == "main" && b.current));
        assert_eq!(p.run("website", &GitOp::SwitchBranch("main".into())).unwrap(), "Switched to main.");
        assert_eq!(p.run("website", &GitOp::StageHunks { path: "src/main.rs".into(), hunks: vec![0] }).unwrap(), "Staged 1 part of src/main.rs.");
        assert!(p.run("website", &GitOp::StageHunks { path: "src/main.rs".into(), hunks: vec![5] }).unwrap_err().contains("Part 6 does not exist"));
        assert_eq!(p.working("website").unwrap().last.unwrap().subject(), "Change number 0");
        let r = p.run("website", &GitOp::Amend { message: Some("Reworded".into()), signoff: true }).unwrap();
        assert!(r.starts_with("Amended: the last commit is now fed"), "{r}");
        let first = p.log("website", 0, 1).unwrap().0.remove(0);
        assert!(first.message.starts_with("Reworded") && first.message.contains("Signed-off-by"));
        // a fetch, a pull and a push plan against the clone, run as a job and end with what they did
        assert!(p.plan_net("notes", &NetOp::Fetch).unwrap_err().contains("no origin"));
        let card = p.plan_net("website", &NetOp::Pull).unwrap();
        assert_eq!(card.title, "Pull over local changes?");
        p.start_net("website", &NetOp::Pull).unwrap();
        assert!(p.start_net("website", &NetOp::Fetch).unwrap_err().contains("still running") || matches!(p.job(), JobState::Done { .. }));
        assert!(matches!(p.job(), JobState::Done { result: Ok(_), .. }));
        assert_eq!(p.working("website").unwrap().behind, 0);
        p.start_net("website", &NetOp::Push).unwrap();
        assert!(matches!(p.job(), JobState::Done { ref title, result: Ok(ref t) } if t == "Pushed website." && !title.is_empty()));
        assert_eq!(p.working("website").unwrap().ahead, 0);
        assert!(p.plan_net("website", &NetOp::Push).unwrap_err().contains("Nothing to push"));
    }
}
