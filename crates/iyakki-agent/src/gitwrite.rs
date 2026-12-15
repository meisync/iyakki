//! The words and the rules of the assistant's repository tools (`git_status`, `git_log`, `git_diff` free; `git_stage`, `git_unstage`, `git_commit` ask):
//! what a stage, an unstage or a commit comes to against where a clone stands, and how a status, a log and a diff read as text. Pure functions over
//! the Git tile's own data (`gitbrowse`), so the tools in `gitworktools.rs` are glue and the rules are tested without a git program.
//!
//! The same rules and the same words are the SDK app's (`iyakki_ui_sdk::git::plan_for`, F-SDK-1520): the SDK cannot be depended on from here, so
//! `iyakki-apps` has a test that puts both on the same clone and compares the card line by line (KI-1707 is the cost: two copies to keep in step).

use crate::gitbrowse::{self as gb, ChangeKind, Working};

/// The most files a card lists (the rest are counted).
pub const PLAN_LIST: usize = 12;
/// The longest commit message a tool takes.
pub const MESSAGE_MAX: usize = 4000;
/// The most characters of a diff a tool answer holds.
pub const DIFF_CHARS: usize = 16_000;
/// The most commits `git_log` answers.
pub const LOG_MAX: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteOp {
    Stage(Vec<String>),
    StageAll,
    Unstage(Vec<String>),
    Commit(String),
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

/// The title and the body of the card of an op, or the sentence that says why it cannot be done. The body is what follows the title line.
pub fn write_plan(w: &Working, op: &WriteOp) -> Result<(String, Vec<String>), String> {
    let find = |p: &str| w.changes.iter().find(|c| c.path == p).ok_or_else(|| format!("{p} is not a changed file of this repository."));
    match op {
        WriteOp::Stage(paths) | WriteOp::Unstage(paths) => {
            let stage = matches!(op, WriteOp::Stage(_));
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
            let (verb, tail) = if stage { ("Stage", "They go into the next commit; nothing else changes.") } else { ("Unstage", "They leave the next commit; the files keep their changes.") };
            let mut body = listed(&rows);
            body.push(tail.into());
            Ok((format!("{verb} {}", files_word(rows.len())), body))
        }
        WriteOp::StageAll => {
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
            let mut body = listed(&rows);
            body.push("They go into the next commit; nothing else changes.".into());
            Ok((format!("Stage {}", files_word(rows.len())), body))
        }
        WriteOp::Commit(message) => {
            let msg = message.trim();
            if msg.is_empty() {
                return Err("Write a message for the commit first.".into());
            }
            if msg.chars().count() > MESSAGE_MAX || msg.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                return Err("The message is too long or has characters a message cannot hold.".into());
            }
            if w.status.branch.is_empty() {
                return Err("No branch is checked out: switch to a branch before you commit.".into());
            }
            if w.changes.iter().any(|c| c.kind == ChangeKind::Conflicted) {
                return Err("A file has a conflict: resolve it first.".into());
            }
            let rows: Vec<(char, &str)> = w.changes.iter().filter(|c| c.staged).map(|c| (c.kind.letter(), c.path.as_str())).collect();
            if rows.is_empty() {
                return Err("Nothing is staged: stage the files to commit first.".into());
            }
            let mut body = listed(&rows);
            let later = w.changes.iter().filter(|c| c.staged && c.unstaged).count();
            if later > 0 {
                body.push(format!("{} of them changed again after staging: only the staged part is committed.", files_word(later)));
            }
            body.push(format!("Message: {}", msg.lines().next().unwrap_or("")));
            body.push("Nothing is pushed: the commit stays on this computer.".into());
            Ok((format!("Commit {} on {}", files_word(rows.len()), w.status.branch), body))
        }
    }
}

/// `YYYY-MM-DD HH:MM` (UTC) from unix seconds.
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

/// Where a clone stands, as the answer of `git_status`.
pub fn status_text(name: &str, w: &Working) -> String {
    let s = &w.status;
    let mut out = vec![format!("{name}: {}", if s.branch.is_empty() { "no branch checked out".to_string() } else { format!("on {}", s.branch) })];
    if !s.upstream.is_empty() {
        out.push(match (s.ahead, s.behind) {
            (0, 0) => format!("tracks {}: up to date", s.upstream),
            (a, b) => format!("tracks {}: {a} ahead, {b} behind", s.upstream),
        });
    }
    if w.changes.is_empty() && w.more == 0 {
        out.push("No changes: the working copy matches the last commit.".into());
    } else {
        out.push(format!("Changed files ({}{}):", w.changes.len(), if w.more > 0 { format!(" and {} more not listed", w.more) } else { String::new() }));
        for c in &w.changes {
            let mark = match (c.staged, c.unstaged) {
                (true, true) => "staged, changed again",
                (true, false) => "staged",
                _ => "not staged",
            };
            out.push(format!("{}  {} ({}, {})", c.kind.letter(), c.path, c.kind.word(), mark));
        }
    }
    out.join("\n")
}

/// The commits, newest first.
pub fn log_text(name: &str, commits: &[gb::CommitInfo], more: bool) -> String {
    if commits.is_empty() {
        return format!("{name}: no commits yet.");
    }
    let mut out = vec![format!("{name}: the last {} commits{}", commits.len(), if more { " (older ones follow)" } else { "" })];
    for c in commits {
        out.push(format!("{} · {} · {} · {}", c.short(), fmt_time(c.when), c.author, c.subject()));
    }
    out.join("\n")
}

/// A diff as plain text, cut at [`DIFF_CHARS`] with a sentence that says so.
pub fn diff_text(title: &str, d: &gb::Diff) -> String {
    if d.too_large {
        return format!("{title}: this change is too large to show.");
    }
    if d.files.is_empty() {
        return format!("{title}: no lines to show (a new, empty or binary file).");
    }
    let mut out = String::new();
    let mut cut = false;
    'files: for f in &d.files {
        for l in &f.lines {
            if out.chars().count() + l.text.chars().count() + 1 > DIFF_CHARS {
                cut = true;
                break 'files;
            }
            out.push_str(&l.text);
            out.push('\n');
        }
    }
    let (add, del) = d.files.iter().fold((0, 0), |(a, r), f| (a + f.added, r + f.removed));
    format!("{title}: {} · +{add} -{del}\n{out}{}", files_word(d.files.len()), if cut { "…(cut here: the diff is longer)\n" } else { "" })
}
