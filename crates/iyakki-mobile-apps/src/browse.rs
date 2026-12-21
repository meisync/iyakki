//! The phone's WORKSPACE BROWSER (EXPERIMENTAL; F-MOB-176..180; docs/development/MOBILE-CLIENT-PLAN.md section 18): the folders and files of
//! a workspace of the paired computer and the runs of that workspace, read from the phone. The phone never touches a file: it asks the computer
//! three small questions (`browse.dir`, `browse.file`, `browse.runs`, all under `work.read`) and draws the answers.
//!
//! The order of the computer's side is the rule, as for the agent inbox: read the call, the scope of the DEVICE, the path (relative, clean,
//! bounded, no `..`), and only then the port, which is the core's own call and makes the person's role checks and its own audit. A secret-looking
//! name is listed (the person knows it is there) but never previewed. Nothing here has a socket, a file or a clock.

use crate::scope::{Scope, ScopeSet};
use crate::wire::{agents_body, cells, esc, num, row, word, Answer, Call, CODE_BAD, CODE_REFUSED, CODE_SCOPE, CODE_UNAVAILABLE, CODE_UNKNOWN, MAX_ROWS};
use iyakki_ui_sdk::agentinbox::{AgentList, AgentRun};
use iyakki_ui_sdk::work::WorkError;
use std::collections::BTreeMap;

/// The longest relative path and its deepest nesting.
pub const MAX_PATH: usize = 512;
pub const MAX_DEPTH: usize = 32;
/// The most bytes of a file the phone previews.
pub const MAX_PREVIEW: usize = 64 * 1024;

/// The calls of this browser, all read scope.
pub const BROWSE_CALLS: [(&str, Scope); 3] = [("browse.dir", Scope::WorkRead), ("browse.file", Scope::WorkRead), ("browse.runs", Scope::WorkRead)];

/// A relative path inside a workspace, cleaned: `.` and empty parts dropped, no `..`, no root, no backslash, no control character.
pub fn clean_path(p: &str) -> Result<String, &'static str> {
    if p.len() > MAX_PATH {
        return Err("That path is too long.");
    }
    if p.starts_with('/') || p.contains('\\') || p.chars().any(|c| c.is_control()) || p.split('/').next().map(|f| f.len() == 2 && f.ends_with(':')).unwrap_or(false) {
        return Err("That is not a path inside the workspace.");
    }
    let mut parts = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err("A path may not leave the workspace."),
            x => parts.push(x),
        }
    }
    if parts.len() > MAX_DEPTH {
        return Err("That path is too deep.");
    }
    Ok(parts.join("/"))
}

/// The folder above a path (the workspace's top for a top-level name).
pub fn parent_of(p: &str) -> String {
    p.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default()
}

/// The breadcrumb: the path and the shown name of each step, starting at the workspace's top (an empty name: the screen writes the workspace's).
pub fn crumbs(p: &str) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), String::new())];
    let mut acc = String::new();
    for part in p.split('/').filter(|x| !x.is_empty()) {
        if !acc.is_empty() {
            acc.push('/');
        }
        acc.push_str(part);
        out.push((acc.clone(), part.to_string()));
    }
    out
}

/// A name that very likely holds a secret: listed, never previewed.
pub fn is_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == ".env" || n.starts_with(".env.") || n == ".netrc" || n == "credentials.json" || n.starts_with("id_rsa") || n.starts_with("id_ed25519") || n.starts_with("id_ecdsa") || n.ends_with(".pem") || n.ends_with(".key") || n.ends_with(".p12") || n.ends_with(".pfx")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DirList {
    pub entries: Vec<DirEntry>,
    /// How many entries the folder holds; more than `entries.len()` when the list was cut.
    pub total: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FilePreview {
    pub text: String,
    /// The whole size of the file in bytes.
    pub size: u64,
    pub truncated: bool,
}

/// What the computer gives the browser. The real one is the core's call over its files facet and its workspaces (F-MOB-182); every method
/// is the person's own right on the computer, checked there.
pub trait BrowsePort {
    fn dir(&mut self, space: &str, path: &str) -> Result<Vec<DirEntry>, WorkError>;
    /// The file's bytes, up to the bound plus one so the end can be told; the whole size.
    fn file(&mut self, space: &str, path: &str) -> Result<(Vec<u8>, u64), WorkError>;
    fn runs(&mut self, space: &str) -> Result<Vec<AgentRun>, WorkError>;
}

fn sorted(mut v: Vec<DirEntry>) -> Vec<DirEntry> {
    v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.name.cmp(&b.name)));
    v
}

pub fn dir_body(entries: Vec<DirEntry>) -> Vec<String> {
    let total = entries.len();
    let entries = sorted(entries);
    let shown = entries.len().min(MAX_ROWS);
    let mut out = vec![row(&[total.to_string(), (total > shown).to_string()])];
    out.extend(entries.iter().take(MAX_ROWS).map(|e| row(&[e.name.clone(), (if e.dir { "d" } else { "f" }).to_string(), e.size.to_string(), e.mtime.to_string()])));
    out
}

pub fn dir_read(body: &[String]) -> DirList {
    let head = body.first().map(|l| cells(l)).unwrap_or_default();
    let entries: Vec<DirEntry> = body.iter().skip(1).take(MAX_ROWS).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| DirEntry { name: word(&c, 0), dir: word(&c, 1) == "d", size: num::<u64>(&c, 2), mtime: num::<i64>(&c, 3) }).collect();
    DirList { total: word(&head, 0).parse().unwrap_or(entries.len()), truncated: word(&head, 1) == "true", entries }
}

pub fn file_body(text: &str, size: u64, truncated: bool) -> Vec<String> {
    vec![row(&[size.to_string(), truncated.to_string()]), esc(text)]
}

pub fn file_read(body: &[String]) -> FilePreview {
    let head = body.first().map(|l| cells(l)).unwrap_or_default();
    FilePreview { size: word(&head, 0).parse().unwrap_or(0), truncated: word(&head, 1) == "true", text: body.get(1).map(|t| crate::wire::unesc(t)).unwrap_or_default() }
}

/// The text of at most `MAX_PREVIEW` bytes, cut on a character edge; a file with a NUL or bytes that are not UTF-8 is not text.
fn preview_of(bytes: &[u8], size: u64) -> Result<FilePreview, &'static str> {
    const NOT_TEXT: &str = "This file is not text, so it is not shown on the phone.";
    let head = &bytes[..bytes.len().min(MAX_PREVIEW)];
    if head.contains(&0) {
        return Err(NOT_TEXT);
    }
    let text = match std::str::from_utf8(head) {
        Ok(t) => t,
        // the cut fell inside a character: keep what is whole
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&head[..e.valid_up_to()]).map_err(|_| NOT_TEXT)?,
        Err(_) => return Err(NOT_TEXT),
    };
    Ok(FilePreview { text: text.to_string(), size, truncated: (text.len() as u64) < size })
}

fn bad(call: &Call, sentence: &str) -> Answer {
    Answer::no(call.id, &call.name, CODE_BAD, sentence)
}

fn refusal(call: &Call, e: WorkError) -> Answer {
    match e {
        WorkError::Unavailable => Answer::no(call.id, &call.name, CODE_UNAVAILABLE, &e.words()),
        WorkError::Refused(w) => Answer::no(call.id, &call.name, CODE_REFUSED, &w),
    }
}

fn space_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') && !s.starts_with('.')
}

/// Answer one browse call line for a device that holds `scopes`. `audit(action, detail)` hears `mobile.call.refused` for a scope refusal and
/// `mobile.call.file` for each file opened (the workspace and the path's name, never the content).
pub fn serve_browse(port: &mut dyn BrowsePort, scopes: ScopeSet, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    let call = match Call::parse(line) {
        Ok(c) => c,
        Err(e) => return Answer::no(0, "?", CODE_BAD, &e).text(),
    };
    let Some(scope) = BROWSE_CALLS.iter().find(|(n, _)| *n == call.name).map(|(_, s)| *s) else {
        return Answer::no(call.id, &call.name, CODE_UNKNOWN, "This computer has no such call for a phone.").text();
    };
    let want = if call.name == "browse.runs" { 1 } else { 2 };
    if !scopes.has(scope) {
        audit("mobile.call.refused", &format!("{} lacks {}", call.name, scope.word()));
        return Answer::no(call.id, &call.name, CODE_SCOPE, scope.lacking()).text();
    }
    if call.args.len() != want {
        return bad(&call, "The call has the wrong number of arguments.").text();
    }
    let space = call.args[0].clone();
    if !space_ok(&space) {
        return bad(&call, "That is not a workspace name.").text();
    }
    let path = if want == 2 {
        match clean_path(&call.args[1]) {
            Ok(p) => p,
            Err(s) => return bad(&call, s).text(),
        }
    } else {
        String::new()
    };
    let answer = match call.name.as_str() {
        "browse.dir" => port.dir(&space, &path).map(|v| Answer::ok(&call, dir_body(v))).unwrap_or_else(|e| refusal(&call, e)),
        "browse.runs" => port.runs(&space).map(|runs| Answer::ok(&call, agents_body(&AgentList { now: 0, runs }))).unwrap_or_else(|e| refusal(&call, e)),
        "browse.file" => {
            let name = path.rsplit('/').next().unwrap_or("");
            if path.is_empty() {
                bad(&call, "Name a file.")
            } else if is_secret_name(name) {
                Answer::no(call.id, &call.name, CODE_REFUSED, "This file looks like it holds a secret, so it is not shown on the phone.")
            } else {
                match port.file(&space, &path) {
                    Err(e) => refusal(&call, e),
                    Ok((bytes, size)) => match preview_of(&bytes, size) {
                        Ok(p) => {
                            audit("mobile.call.file", &format!("{space} {path}"));
                            Answer::ok(&call, file_body(&p.text, p.size, p.truncated))
                        }
                        Err(s) => Answer::no(call.id, &call.name, CODE_REFUSED, s),
                    },
                }
            }
        }
        _ => Answer::no(call.id, &call.name, CODE_UNKNOWN, "This computer has no such call for a phone."),
    };
    answer.text()
}

/// A computer in memory: the fake of the tests and of the phone's own pictures.
#[derive(Default)]
pub struct MemBrowse {
    dirs: BTreeMap<(String, String), Vec<DirEntry>>,
    files: BTreeMap<(String, String), Vec<u8>>,
    runs: BTreeMap<String, Vec<AgentRun>>,
    /// How many times the port was asked.
    pub touched: usize,
    pub fail: Option<WorkError>,
}

impl MemBrowse {
    pub fn new() -> MemBrowse {
        MemBrowse::default()
    }
    pub fn add_dir(&mut self, space: &str, path: &str, v: Vec<DirEntry>) {
        self.dirs.insert((space.into(), path.into()), v);
    }
    pub fn add_file(&mut self, space: &str, path: &str, text: &str) {
        self.files.insert((space.into(), path.into()), text.as_bytes().to_vec());
    }
    pub fn add_binary(&mut self, space: &str, path: &str) {
        self.files.insert((space.into(), path.into()), vec![0x89, b'P', b'N', b'G', 0, 1, 2]);
    }
    pub fn add_runs(&mut self, space: &str, v: Vec<AgentRun>) {
        self.runs.insert(space.into(), v);
    }
    fn gate(&mut self) -> Result<(), WorkError> {
        self.touched += 1;
        self.fail.clone().map_or(Ok(()), Err)
    }
}

impl BrowsePort for MemBrowse {
    fn dir(&mut self, space: &str, path: &str) -> Result<Vec<DirEntry>, WorkError> {
        self.gate()?;
        self.dirs.get(&(space.into(), path.into())).cloned().ok_or_else(|| WorkError::Refused("There is no such folder in this workspace.".into()))
    }
    fn file(&mut self, space: &str, path: &str) -> Result<(Vec<u8>, u64), WorkError> {
        self.gate()?;
        let b = self.files.get(&(space.into(), path.into())).ok_or_else(|| WorkError::Refused("There is no such file in this workspace.".into()))?;
        Ok((b.iter().take(MAX_PREVIEW + 1).copied().collect(), b.len() as u64))
    }
    fn runs(&mut self, space: &str) -> Result<Vec<AgentRun>, WorkError> {
        self.gate()?;
        Ok(self.runs.get(space).cloned().unwrap_or_default())
    }
}
