//! The commands of a background run go through the toolbox (KI-5958, F-IDE-160, D-BGAGENTS-1: "inside the toolbox").
//!
//! WHAT: [`ToolboxCommands`] wraps the run's tools. The tool `run_command` (program and arguments) is not run on the host: its line goes to a
//! [`Runner`] (the real one is `toolbox_run`: one hardened short-lived Job in the computer's developer namespace, copy in, patch out). A command that
//! ends with an exit code other than 0 is a failed call with the output; a toolbox that is not there (no cluster, no namespace) is a failed call that
//! says the command was not run on this computer. Every other tool is the host's own and goes down unchanged.
//!
//! HOW TO REMOVE: delete this file, `bgtoolbox_tests.rs`, the `mod` line and the `wrap` in `bgruns::HubStarter`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_shared::agent::{ToolDef, Tools};
use serde_json::Value;

use crate::devmode::toolboxmap::Runner;

const COMMAND: &str = "run_command";

pub struct ToolboxCommands {
    inner: Arc<dyn Tools>,
    toolbox: Arc<dyn Runner>,
    workspace: PathBuf,
}

impl ToolboxCommands {
    pub fn new(inner: Arc<dyn Tools>, toolbox: Arc<dyn Runner>, workspace: PathBuf) -> ToolboxCommands {
        ToolboxCommands { inner, toolbox, workspace }
    }

    fn line(args: &Value) -> Result<String, String> {
        let program = args.get("program").and_then(Value::as_str).filter(|p| !p.is_empty()).ok_or("the command needs a `program`")?;
        let list: Vec<String> = args.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
        Ok(crate::exec::command_line(program, &list))
    }

    fn workspace(&self) -> &Path {
        &self.workspace
    }
}

impl Tools for ToolboxCommands {
    fn defs(&self) -> Vec<ToolDef> {
        self.inner.defs()
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if name != COMMAND {
            return self.inner.call(name, args);
        }
        let line = Self::line(args)?;
        match self.toolbox.run(self.workspace(), "", &line) {
            Ok(o) if o.exit == 0 => Ok(o.output),
            Ok(o) => Err(format!("{}\n[the command ended with exit code {} in the toolbox]", o.output.trim_end(), o.exit)),
            Err(e) => Err(format!("{e} (the command was not run on this computer)")),
        }
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        if name != COMMAND {
            return self.inner.describe(name, args);
        }
        match Self::line(args) {
            Ok(l) => format!("run `{l}` in the workspace's toolbox"),
            Err(_) => self.inner.describe(name, args),
        }
    }
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
}

#[cfg(test)]
#[path = "bgtoolbox_tests.rs"]
mod tests;
