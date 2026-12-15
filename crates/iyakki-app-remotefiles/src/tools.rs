//! The chat tools of the Remote files app (F-SDK-922): every button of the screen has a tool that calls the same function. The free ones only read what
//! the screen shows (the saved connections without a secret, where the screen is, the queue) or close the session; every one that touches the network or
//! changes something asks (the core's approval card is shown before it runs). No tool trusts or forgets a server's identity, replaces a file, answers a
//! question on the screen, types a password or makes, edits or removes a saved connection: those are the person's, on screen.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::remotefiles::{check_name, clean_path, join, safe_name, size_text, Entry, Job, State};
use iyakki_ui_sdk::toolargs::Args;

use crate::{percent, transfer_line, PendKind, RemoteFilesApp, Step};

const NOT_CONNECTED: &str = "Not connected: connect to a saved connection first (remotefiles_connect).";

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let name = "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"}},\"required\":[\"name\"]}";
    vec![
        ToolSpec::new("remotefiles_connections", "List the saved connections (name, protocol, user and server). Never shows a password or a key", none, false),
        ToolSpec::new("remotefiles_status", "Say where the Remote files screen is: not connected, or the connection, the folder and its entries, a question waiting for the person, the last sentence", none, false),
        ToolSpec::new("remotefiles_transfers", "List the transfer queue: each upload and download with its state and progress", none, false),
        ToolSpec::new("remotefiles_disconnect", "Close the open server session and go back to the saved connections", none, false),
        ToolSpec::new(
            "remotefiles_connect",
            "Connect to a saved connection by name. The first time, and when a server's identity changed, the person compares the fingerprint on screen: a tool never trusts a server",
            name,
            true,
        ),
        ToolSpec::new("remotefiles_open", "Open a folder of the server (dir, a path; the way up stays inside the server) and list it", "{\"type\":\"object\",\"properties\":{\"dir\":{\"type\":\"string\"}},\"required\":[\"dir\"]}", true),
        ToolSpec::new(
            "remotefiles_download",
            "Download a file of the open folder (name) into the download folder, or into a folder of the person's files (dir). Never replaces a file on this computer",
            "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"},\"dir\":{\"type\":\"string\"}},\"required\":[\"name\"]}",
            true,
        ),
        ToolSpec::new(
            "remotefiles_upload",
            "Upload a file of the person's own files (path) into the open folder of the server. Never replaces a file on the server",
            "{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}},\"required\":[\"path\"]}",
            true,
        ),
        ToolSpec::new("remotefiles_mkdir", "Make a new folder (a plain name) in the open folder of the server", name, true),
        ToolSpec::new(
            "remotefiles_rename",
            "Rename a file or folder of the open folder (from) to a plain name (to)",
            "{\"type\":\"object\",\"properties\":{\"from\":{\"type\":\"string\"},\"to\":{\"type\":\"string\"}},\"required\":[\"from\",\"to\"]}",
            true,
        ),
        ToolSpec::new("remotefiles_delete", "Delete a file or an empty folder of the open folder of the server (name)", name, true),
        ToolSpec::new(
            "remotefiles_transfer_control",
            "Cancel a running transfer (op cancel, id), continue a failed or cancelled one from the bytes already there (op resume, id) or tidy the finished ones (op clear). Replacing is the person's, on screen",
            "{\"type\":\"object\",\"properties\":{\"op\":{\"type\":\"string\"},\"id\":{\"type\":\"integer\"}},\"required\":[\"op\"]}",
            true,
        ),
    ]
}

impl RemoteFilesApp {
    /// A question or a form is on screen: the person answers it first.
    fn tool_busy(&self) -> Option<String> {
        if matches!(self.step, Step::Card { .. } | Step::Confirm(_) | Step::ConnForm { .. } | Step::NameForm { .. } | Step::PathForm { .. }) || self.dlg.is_some() {
            return Some(format!("The person has a question open on screen ({}); it must be answered first.", self.screen_title()));
        }
        if self.pending.is_some() {
            return Some("Still waiting for the server's answer; ask remotefiles_status in a moment.".into());
        }
        None
    }

    fn tool_session(&self) -> Result<(), String> {
        if self.session.is_some() { Ok(()) } else { Err(NOT_CONNECTED.into()) }
    }

    fn tool_listing(&self) -> String {
        let mut names: Vec<String> = self.entries.iter().take(40).map(|e| if e.is_dir { format!("{}/", e.name) } else { e.name.clone() }).collect();
        if self.entries.len() > 40 {
            names.push(format!("... and {} more", self.entries.len() - 40));
        }
        format!("{} ({} entries): {}", self.path, self.entries.len(), names.join(", "))
    }

    /// What the last job said, as the tool's answer (`Ok` for good news).
    fn tool_outcome(&mut self) -> Result<String, String> {
        if self.pending.is_some() {
            return Ok("Sent. The server has not answered yet: ask remotefiles_status.".into());
        }
        match self.note.clone() {
            Some((t, true)) => Ok(t),
            Some((t, false)) => Err(t),
            None => Ok("Done.".into()),
        }
    }

    fn tool_entry(&self, name: &str) -> Result<Entry, String> {
        self.entries.iter().find(|e| e.name == name).cloned().ok_or_else(|| format!("no entry called {name} in {}.", self.path))
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the calls the screens use.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        self.poll();
        match tool {
            "remotefiles_connections" => {
                let conns = self.port.connections();
                if conns.is_empty() {
                    return Ok("No connection is saved.".into());
                }
                Ok(conns.iter().map(|c| format!("{}: {} {}@{}:{}", c.name, c.proto.label(), c.user, c.host, c.port)).collect::<Vec<_>>().join("\n"))
            }
            "remotefiles_status" => {
                let mut out = match (&self.step, self.session) {
                    (Step::Browse, Some(_)) => format!("Connected to {}, folder {}", self.conn, self.tool_listing()),
                    (Step::Transfers, Some(_)) => format!("Connected to {}, the transfer queue is shown.", self.conn),
                    _ => "Not connected.".to_string(),
                };
                if let Some(why) = self.tool_busy() {
                    out.push_str(&format!(" {why}"));
                }
                if let Some((n, _)) = &self.note {
                    out.push_str(&format!(" Last: {n}"));
                }
                Ok(out)
            }
            "remotefiles_transfers" => {
                let list = self.port.transfers();
                if list.is_empty() {
                    return Ok("No transfer.".into());
                }
                Ok(list
                    .iter()
                    .map(|t| format!("{} {} {} - {} {}", t.id, if t.download { "Download" } else { "Upload" }, t.remote.rsplit('/').next().unwrap_or(""), transfer_line(t), percent(t)).trim().to_string())
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "remotefiles_disconnect" => {
                if self.session.is_none() {
                    return Ok("Not connected.".into());
                }
                self.pending = None;
                self.dlg = None;
                self.disconnect();
                Ok("Disconnected.".into())
            }
            "remotefiles_connect" => {
                if let Some(why) = self.tool_busy() {
                    return Err(why);
                }
                if self.session.is_some() {
                    return Err(format!("Not possible: already connected to {}; disconnect first.", self.conn));
                }
                let name = args.str("name").map(str::trim).filter(|n| !n.is_empty()).ok_or("Say the name of a saved connection.")?.to_string();
                if !self.port.connections().iter().any(|c| c.name == name) {
                    return Err(format!("There is no saved connection called {name}: remotefiles_connections lists them."));
                }
                self.open_connection(&name);
                if let Step::Card { card, .. } = &self.step {
                    return if card.pinned.is_some() {
                        Err(format!("The connection was refused: the server at {} now shows a different identity than the one the person trusted. Nothing was sent. Only the person can decide what to do, on screen.", card.host))
                    } else {
                        Ok(format!("First contact with {}: the person must compare the fingerprint {} on screen and trust it; a tool never trusts a server.", card.host, card.fingerprint))
                    };
                }
                if self.pending.is_some() {
                    return Ok("Connecting; the server has not answered yet: ask remotefiles_status.".into());
                }
                if self.session.is_some() {
                    return Ok(format!("Connected to {name}. {}", self.tool_listing()));
                }
                Err(self.note.clone().map(|(n, _)| n).unwrap_or_else(|| "Could not connect.".into()))
            }
            "remotefiles_open" => {
                if let Some(why) = self.tool_busy() {
                    return Err(why);
                }
                self.tool_session()?;
                let dir = args.str("dir").ok_or("Say the folder (dir).")?;
                self.step = Step::Browse;
                self.note = None;
                let p = clean_path(dir);
                self.go(&p);
                match self.tool_outcome() {
                    Err(e) => Err(e),
                    Ok(m) if self.pending.is_some() => Ok(m),
                    Ok(_) => Ok(self.tool_listing()),
                }
            }
            "remotefiles_download" => {
                if let Some(why) = self.tool_busy() {
                    return Err(why);
                }
                self.tool_session()?;
                let name = args.str("name").filter(|n| !n.is_empty()).ok_or("Say the name of the file (name).")?;
                let e = self.entries.iter().find(|e| e.name == name).cloned().ok_or_else(|| format!("There is no file called {name} in {}.", self.path))?;
                self.note = None;
                self.start_download(&e, args.str("dir").filter(|d| !d.is_empty()).map(String::from));
                self.tool_outcome()
            }
            "remotefiles_upload" => {
                if let Some(why) = self.tool_busy() {
                    return Err(why);
                }
                self.tool_session()?;
                let path = args.str("path").map(str::trim).filter(|p| !p.is_empty()).ok_or("Say the file to upload (path).")?;
                let base = path.rsplit('/').next().and_then(safe_name).ok_or("That file has no usable name.")?;
                if self.entries.iter().any(|e| e.name == base) {
                    return Err(format!("{base} is already in {} on the server; a tool never replaces a file there.", self.path));
                }
                self.note = None;
                self.start_upload(path);
                self.tool_outcome()
            }
            "remotefiles_mkdir" | "remotefiles_rename" | "remotefiles_delete" => {
                if let Some(why) = self.tool_busy() {
                    return Err(why);
                }
                self.tool_session()?;
                let s = self.session.unwrap_or(0);
                let dir = self.path.clone();
                self.note = None;
                match tool {
                    "remotefiles_mkdir" => {
                        let name = check_name(args.str("name").unwrap_or(""))?;
                        self.submit(Job::Mkdir(s, join(&dir, &name)), PendKind::Change(dir));
                    }
                    "remotefiles_rename" => {
                        let from = check_name(args.str("from").unwrap_or(""))?;
                        let to = check_name(args.str("to").unwrap_or(""))?;
                        self.tool_entry(&from)?;
                        self.submit(Job::Rename(s, join(&dir, &from), join(&dir, &to)), PendKind::Change(dir));
                    }
                    _ => {
                        let name = check_name(args.str("name").unwrap_or(""))?;
                        let e = self.tool_entry(&name)?;
                        self.submit(Job::Delete(s, join(&dir, &e.name), e.is_dir), PendKind::Change(dir));
                    }
                }
                self.tool_outcome()
            }
            "remotefiles_transfer_control" => {
                let op = args.str("op").unwrap_or("");
                let list = self.port.transfers();
                let id = args.uint("id");
                let found = id.and_then(|n| list.iter().find(|t| t.id == n).cloned());
                match op {
                    "clear" => {
                        self.port.clear_finished();
                        self.refresh_transfers();
                        Ok("Finished transfers cleared.".into())
                    }
                    "cancel" | "resume" => {
                        let Some(n) = id else { return Err("Say which transfer (id).".into()) };
                        let t = found.ok_or_else(|| format!("There is no transfer {n}: remotefiles_transfers lists them."))?;
                        if op == "cancel" {
                            self.port.cancel_transfer(t.id);
                            self.refresh_transfers();
                            return Ok(format!("Cancelling transfer {}.", t.id));
                        }
                        if !matches!(t.state, State::Failed | State::Cancelled) {
                            return Err(format!("Only a failed or cancelled transfer can be continued; transfer {} is {}.", t.id, transfer_line(&t)));
                        }
                        self.port.retry_transfer(t.id)?;
                        self.refresh_transfers();
                        Ok(format!("Continuing transfer {} from the bytes already there ({} so far).", t.id, size_text(t.done)))
                    }
                    _ => Err("op is cancel, resume or clear.".into()),
                }
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}
