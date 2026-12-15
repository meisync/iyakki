//! The clones of one workspace (D-WS-CLONES-1210): the pure rules for a workspace that holds several git clones, from one or more
//! remotes (also the same remote twice, for two branches). The list is `repos` in `.iyakki/project.json` ([`RepoEntry`]); this file
//! says how that list is read (a project.json without it is ONE clone at the workspace root), which clone a path belongs to, and what
//! an add or a remove may do. No git is run and nothing is written here; the agent does that after these checks.

use std::collections::HashSet;
use std::path::Path;

use crate::gitsite::{self, ParseOptions, RepoEntry, RepoUrl};

/// The most clones one workspace holds.
pub const MAX_CLONES: usize = 20;
/// The path of the clone at the workspace root.
pub const ROOT: &str = ".";

/// The clones of a workspace as the person sees them. A project.json without a list is ONE clone at the root (the way every workspace
/// worked before clones were listed); with a list, the root is added in front when it is itself a repository and is not listed.
pub fn effective(repos: &[RepoEntry], root_is_repo: bool) -> Vec<RepoEntry> {
    let root = || RepoEntry { path: ROOT.into(), state: "cloned".into(), ..Default::default() };
    if repos.is_empty() {
        return vec![root()];
    }
    let mut v: Vec<RepoEntry> = Vec::with_capacity(repos.len() + 1);
    if root_is_repo && !repos.iter().any(|r| normalize_rel(&r.path).as_deref() == Some(ROOT)) {
        v.push(root());
    }
    v.extend(repos.iter().cloned());
    v
}

/// `a/b`, `./a/b/` and `a//b` give `a/b`; an absolute path, `..` or a backslash gives `None`; the root (or an empty text) gives `.`.
pub fn normalize_rel(rel: &str) -> Option<String> {
    let rel = rel.trim();
    if rel.starts_with('/') || rel.contains('\\') || rel.chars().any(|c| c.is_control()) {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => return None,
            p => parts.push(p),
        }
    }
    Some(if parts.is_empty() { ROOT.to_string() } else { parts.join("/") })
}

/// The clone a path (relative to the workspace root) belongs to: the one with the longest matching folder.
pub fn clone_of<'a>(clones: &'a [RepoEntry], rel: &str) -> Option<&'a RepoEntry> {
    let rel = normalize_rel(rel)?;
    clones
        .iter()
        .filter_map(|c| normalize_rel(&c.path).map(|p| (p, c)))
        .filter(|(p, _)| p == ROOT || rel == *p || rel.starts_with(&format!("{p}/")))
        .max_by_key(|(p, _)| if p == ROOT { 0 } else { p.len() })
        .map(|(_, c)| c)
}

#[derive(Clone, Debug, Default)]
pub struct AddRequest {
    pub url: String,
    pub branch: String,
    /// A plain folder name inside the workspace; empty: made from the address.
    pub folder: String,
    pub depth: u32,
}

#[derive(Clone, Debug)]
pub struct AddPlan {
    pub url: RepoUrl,
    /// The entry to record (state `pending`).
    pub entry: RepoEntry,
}

/// Every check of an add before anything is started: no network, no write. Only https and ssh addresses (a local one only when
/// `allow_local`, for tests); no password, token or user part in an https address and nothing after `?` or `#`; a plain folder inside the
/// workspace that is new or empty; at most [`MAX_CLONES`] clones.
pub fn plan_add(root: &Path, repos: &[RepoEntry], req: &AddRequest, allow_local: bool) -> Result<AddPlan, String> {
    if repos.len() >= MAX_CLONES {
        return Err(format!("a workspace holds at most {MAX_CLONES} clones; remove one first"));
    }
    let raw = req.url.trim();
    if raw.contains('?') || raw.contains('#') {
        return Err("a repository address has no `?` or `#` part (a secret could hide in it): give the plain address and the branch separately".into());
    }
    let url = gitsite::parse(raw, ParseOptions { allow_local }).map_err(|e| gitsite::redact_url(&e))?;
    match url.scheme {
        gitsite::Scheme::Http => return Err("http:// is not encrypted; use the https:// address".into()),
        gitsite::Scheme::Https if url.user.is_some() => {
            return Err("an https address has no user part (it could be a token): remove it; a private repository signs in with the saved Git connection".into());
        }
        _ => {}
    }
    if !gitsite::valid_branch(&req.branch) {
        return Err("that is not a branch name".into());
    }
    if req.depth > 1_000_000 {
        return Err("the depth is too large".into());
    }
    let taken: HashSet<String> = repos.iter().map(|r| r.path.to_ascii_lowercase()).collect();
    let folder = gitsite::folder_for(root, &url, &req.folder, &taken)?;
    let entry = RepoEntry { url: url.url.clone(), path: folder, branch: req.branch.clone(), depth: req.depth, state: "pending".into(), ..Default::default() };
    Ok(AddPlan { url, entry })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovePlan {
    pub path: String,
    pub delete_files: bool,
}

/// What a remove may do: forget the clone (the files stay) or forget it and delete its folder. The workspace's own root clone is never removed.
pub fn plan_remove(repos: &[RepoEntry], path: &str, delete_files: bool) -> Result<RemovePlan, String> {
    let p = normalize_rel(path).ok_or("that path is not inside the workspace")?;
    if p == ROOT {
        return Err("the clone at the root is the workspace itself: remove the workspace instead, or name a clone folder".into());
    }
    if !repos.iter().any(|r| normalize_rel(&r.path).as_deref() == Some(p.as_str())) {
        let names: Vec<&str> = repos.iter().map(|r| r.path.as_str()).collect();
        return Err(format!("there is no clone `{p}` in this workspace; the clones are: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
    }
    Ok(RemovePlan { path: p, delete_files })
}

#[cfg(test)]
#[path = "wsclones_tests.rs"]
mod tests;
