//! A background run's file writes stay inside ITS workspace folder (F-IDE-162: "one workspace never writes into another's folder").
//!
//! WHAT: [`WorkspaceConfined`] wraps the run's tools. A file-writing tool (`write_file`, `edit_file`, `Write`, `Edit`, `MultiEdit`, `NotebookEdit`) is
//! given the path as the workspace resolves it ([`iyakki_shared::workspace::resolve_in`]: no `..` out of the folder, no symlink pointing out of it, the
//! result a real path) and nothing else: a path that leaves the folder, through `..`, an absolute path or a symlink (for one, a link in workspace A that
//! points into workspace B), is refused in words and nothing is written. The resolved real path replaces the one the model gave, so the tool below cannot
//! follow a link that changed between the check and the write. Every other tool goes down unchanged.
//!
//! HOW TO REMOVE: delete this file, `bgconfine_tests.rs`, the `mod` line and the `WorkspaceConfined::new` in `bgruns::HubStarter`.

use std::path::PathBuf;
use std::sync::Arc;

use iyakki_shared::agent::{ToolDef, Tools};
use serde_json::Value;

pub struct WorkspaceConfined {
    inner: Arc<dyn Tools>,
    folder: PathBuf,
}

const WRITERS: [&str; 6] = ["write_file", "edit_file", "Write", "Edit", "MultiEdit", "NotebookEdit"];

/// The argument names a writing tool names its file by.
const PATH_KEYS: [&str; 3] = ["path", "file_path", "notebook_path"];

impl WorkspaceConfined {
    pub fn new(inner: Arc<dyn Tools>, folder: PathBuf) -> WorkspaceConfined {
        WorkspaceConfined { inner, folder }
    }

    /// The arguments with every path as the workspace resolves it, or the refusal.
    fn confined(&self, name: &str, args: &Value) -> Result<Value, String> {
        let mut out = args.clone();
        let mut seen = false;
        for k in PATH_KEYS {
            if let Some(p) = args.get(k).and_then(Value::as_str) {
                seen = true;
                let real = iyakki_shared::workspace::resolve_in(&self.folder, p).map_err(|e| format!("{name} refused: {e}"))?;
                out[k] = Value::String(real.to_string_lossy().into_owned());
            }
        }
        if !seen {
            return Err(format!("{name} refused: it names no file, so it cannot be kept inside the workspace"));
        }
        Ok(out)
    }
}

impl Tools for WorkspaceConfined {
    fn defs(&self) -> Vec<ToolDef> {
        self.inner.defs()
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if !WRITERS.contains(&name) {
            return self.inner.call(name, args);
        }
        let args = self.confined(name, args)?;
        self.inner.call(name, &args)
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        self.inner.describe(name, args)
    }
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
}

#[cfg(test)]
#[path = "bgconfine_tests.rs"]
mod tests;
