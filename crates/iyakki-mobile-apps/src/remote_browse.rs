//! The phone's side of the two browsers (F-MOB-180, EXPERIMENTAL): [`RemoteBrowse`] asks the computer for a folder, a file, the runs of a
//! workspace, a page of the feature matrix and one row, and NEVER waits (the same rule as `RemoteAgents`): a question is put in the link's queue
//! once, the screen shows `Asking the computer...` until the answer, the last answer is kept per question (32 of each kind, the oldest dropped)
//! and a refusal is kept as the computer's own sentence. A question is asked again only on `refresh_*` or after the connection dropped. The
//! phone checks its scopes first only to spare a round trip; the computer's check is the one that counts. Run (`features.act`) is a write: its
//! outcome is told through the link's `take_said`.

use crate::browse::{dir_read, file_read, DirList, FilePreview};
use crate::features::{page_read, row_read, Page, RowDetail};
use crate::remote::{Shared, SENT};
use crate::scope::Scope;
use crate::wire::{agents_read, unesc};
use iyakki_ui_sdk::agentinbox::AgentList;
use iyakki_ui_sdk::work::WorkspaceRun;

/// The most answers kept of each kind.
pub const MAX_KEPT: usize = 32;

/// What a screen is told for a question.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen<T> {
    /// Not answered yet (say `remote::ASKING`).
    Asking,
    /// The computer's last answer.
    Said(T),
    /// A sentence for the person: the device lacks the scope, or the computer refused in words.
    No(String),
}

type Slot<T> = Vec<(String, Result<T, String>)>;

/// The answers kept by the link.
#[derive(Default)]
pub struct Kept {
    dirs: Slot<DirList>,
    files: Slot<FilePreview>,
    runs: Slot<AgentList>,
    pages: Slot<Page>,
    rows: Slot<RowDetail>,
    /// The computer's last sentence about a Run, for the row's screen.
    pub(crate) last_act: Option<String>,
}

fn keep<T>(v: &mut Slot<T>, key: &str, val: Result<T, String>) {
    v.retain(|(k, _)| k != key);
    v.push((key.to_string(), val));
    if v.len() > MAX_KEPT {
        v.drain(..1);
    }
}

fn find<T: Clone>(v: &Slot<T>, key: &str) -> Option<Seen<T>> {
    v.iter().find(|(k, _)| k == key).map(|(_, r)| match r {
        Ok(t) => Seen::Said(t.clone()),
        Err(s) => Seen::No(s.clone()),
    })
}

impl Kept {
    /// An answer of the computer for the call `name` asked with the key `key` (its arguments joined by a tab).
    pub(crate) fn put(&mut self, name: &str, key: &str, result: Result<Vec<String>, (String, String)>, said: &mut Vec<String>) {
        let words = |e: (String, String)| e.1;
        match name {
            "browse.dir" => keep(&mut self.dirs, key, result.map(|b| dir_read(&b)).map_err(words)),
            "browse.file" => keep(&mut self.files, key, result.map(|b| file_read(&b)).map_err(words)),
            "browse.runs" => keep(&mut self.runs, key, result.map(|b| agents_read(&b)).map_err(words)),
            "features.page" => keep(&mut self.pages, key, result.map(|b| page_read(&b)).map_err(words)),
            "features.row" => keep(&mut self.rows, key, result.map_err(words).and_then(|b| row_read(&b).ok_or_else(|| "The computer sent no such row.".to_string()))),
            "features.act" => {
                let sentence = match result {
                    Ok(b) => b.first().map(|l| unesc(l)).unwrap_or_default(),
                    Err((_, why)) => why,
                };
                self.last_act = Some(sentence.clone());
                said.push(sentence);
            }
            _ => {}
        }
    }

    pub fn len(&self) -> usize {
        self.dirs.len() + self.files.len() + self.runs.len() + self.pages.len() + self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct RemoteBrowse {
    link: Shared,
}

impl RemoteBrowse {
    pub fn new(link: Shared) -> RemoteBrowse {
        RemoteBrowse { link }
    }

    /// How many answers are kept (for the tests and the page's measurements).
    pub fn cached(&self) -> usize {
        self.link.borrow().browse.len()
    }

    fn ask<T: Clone>(&self, name: &str, args: &[&str], look: impl Fn(&Kept, &str) -> Option<Seen<T>>) -> Seen<T> {
        let mut l = self.link.borrow_mut();
        if !l.scopes().has(Scope::WorkRead) {
            return Seen::No(Scope::WorkRead.lacking().to_string());
        }
        let key = args.join("\t");
        if let Some(s) = look(&l.browse, &key) {
            return s;
        }
        if !l.pending(name, &key) {
            l.ask(name, args);
        }
        Seen::Asking
    }

    fn again(&self, name: &str, args: &[&str]) {
        let mut l = self.link.borrow_mut();
        if l.scopes().has(Scope::WorkRead) && !l.pending(name, &args.join("\t")) {
            l.ask(name, args);
        }
    }

    /// The person's workspaces on the computer (`agents.workspaces`, read scope), asked once like the rest.
    pub fn spaces(&mut self) -> Seen<Vec<WorkspaceRun>> {
        let mut l = self.link.borrow_mut();
        if !l.scopes().has(Scope::WorkRead) {
            return Seen::No(Scope::WorkRead.lacking().to_string());
        }
        match l.spaces_said() {
            Some(v) => Seen::Said(v),
            None => {
                if !l.pending("agents.workspaces", "") {
                    l.read("agents.workspaces", "");
                }
                Seen::Asking
            }
        }
    }
    pub fn refresh_spaces(&mut self) {
        let mut l = self.link.borrow_mut();
        if l.scopes().has(Scope::WorkRead) && !l.pending("agents.workspaces", "") {
            l.read("agents.workspaces", "");
        }
    }

    /// Whether this device may run or open a feature (the control scope).
    pub fn can_act(&self) -> bool {
        self.link.borrow().scopes().has(Scope::WorkControl)
    }
    /// The computer's last sentence about a Run.
    pub fn last_act(&self) -> Option<String> {
        self.link.borrow().browse.last_act.clone()
    }
    pub fn clear_act(&mut self) {
        self.link.borrow_mut().browse.last_act = None;
    }

    pub fn dir(&mut self, space: &str, path: &str) -> Seen<DirList> {
        self.ask("browse.dir", &[space, path], |k, key| find(&k.dirs, key))
    }
    pub fn refresh_dir(&mut self, space: &str, path: &str) {
        self.again("browse.dir", &[space, path]);
    }
    pub fn file(&mut self, space: &str, path: &str) -> Seen<FilePreview> {
        self.ask("browse.file", &[space, path], |k, key| find(&k.files, key))
    }
    pub fn runs(&mut self, space: &str) -> Seen<AgentList> {
        self.ask("browse.runs", &[space], |k, key| find(&k.runs, key))
    }
    pub fn refresh_runs(&mut self, space: &str) {
        self.again("browse.runs", &[space]);
    }
    pub fn page(&mut self, status: &str, area: &str, text: &str, offset: usize) -> Seen<Page> {
        let o = offset.to_string();
        self.ask("features.page", &[status, area, text, &o], |k, key| find(&k.pages, key))
    }
    pub fn row(&mut self, id: &str) -> Seen<RowDetail> {
        self.ask("features.row", &[id], |k, key| find(&k.rows, key))
    }

    /// Run or open a feature on the computer. Needs the control scope (said at once when the device lacks it); the outcome is the computer's own
    /// sentence, told through `Link::take_said` when it arrives.
    pub fn act(&mut self, id: &str) -> Result<String, String> {
        let mut l = self.link.borrow_mut();
        if !l.scopes().has(Scope::WorkControl) {
            return Err(Scope::WorkControl.lacking().to_string());
        }
        l.ask("features.act", &[id]);
        Ok(SENT.to_string())
    }
}
