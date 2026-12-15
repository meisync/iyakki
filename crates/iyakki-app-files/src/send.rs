//! F-SDK-5903a write side (D-BULKCOPY-1): a copy of the person's own files (a file, or a folder walked and counted) INTO a server place. One warning card names the server,
//! host:port, folder, files and bytes and that the files there WILL BE REPLACED; one Yes covers that copy only; the place queues each file in the core's transfer queue and the
//! core logs the approval and the result. The button and the chat tool `files_copy_to_place` share this.

use iyakki_ui_sdk::files::{join, FilesPort};
use iyakki_ui_sdk::places::SendFile;

use super::{FilesApp, Pending};

/// How many files a folder copy may hold, and how deep it is walked.
const MAX_FILES: usize = 5000;
const MAX_DEPTH: usize = 12;

/// A copy the core's transfer queue is running (place, transfer ids, how many files).
pub(super) struct SendRun {
    place: String,
    ids: Vec<u64>,
    pub(super) done: u64,
    pub(super) total: u64,
}

fn walk(own: &mut dyn FilesPort, path: &str, name: &str, depth: usize, out: &mut Vec<SendFile>) -> Result<(), String> {
    if out.len() > MAX_FILES || depth > MAX_DEPTH {
        return Err(format!("That folder holds more than {MAX_FILES} files or is nested too deep: copy parts of it."));
    }
    let l = own.list(path).map_err(|e| format!("{e:?}"));
    match l {
        Ok(l) => {
            for e in l.entries {
                let (p, n) = (join(path, &e.name), join(name, &e.name));
                if e.is_dir {
                    walk(own, &p, &n, depth + 1, out)?;
                } else {
                    out.push(SendFile { local: p, name: n, size: e.size });
                }
            }
            if l.truncated {
                return Err(format!("{path} has more names than can be listed: copy parts of it."));
            }
            Ok(())
        }
        Err(_) => Err(format!("{path} could not be read.")),
    }
}

impl FilesApp {
    /// The files of `path` of My files (a folder is walked, a file is one); names are relative to the folder copied.
    pub(super) fn send_plan(&mut self, path: &str) -> Result<Vec<SendFile>, String> {
        let (dir, base) = match path.rsplit_once('/') {
            Some((d, b)) => (d.to_string(), b.to_string()),
            None => (String::new(), path.to_string()),
        };
        let listing = self.shared.list(&dir).map_err(|_| format!("{path} could not be read."))?;
        let entry = listing.entries.into_iter().find(|e| e.name == base).ok_or_else(|| format!("There is no {path} in My files."))?;
        let mut out = Vec::new();
        if entry.is_dir {
            walk(&mut self.shared, path, &base, 0, &mut out)?;
            if out.is_empty() {
                return Err(format!("{base} holds no files."));
            }
        } else {
            out.push(SendFile { local: path.to_string(), name: base, size: entry.size });
        }
        Ok(out)
    }

    /// The card words (None for the place that does not take a copy), the files, and the target folder.
    fn send_ask(&mut self, place: &str, dir: &str, path: &str) -> Result<(Vec<SendFile>, String), String> {
        if place == "own" || !self.places.sends(place) {
            return Err("That place takes no copy yet: pick a server (SFTP or FTPS) place.".into());
        }
        if self.send.is_some() || self.download.is_some() || self.fetch.is_some() {
            return Err("A copy or download is already running: wait for it to end.".into());
        }
        let files = self.send_plan(path)?;
        let card = self.places.ready(place).map_err(|e| e.sentence())?.send_card(dir, &files).map_err(|e| e.sentence())?;
        Ok((files, card))
    }

    /// The button: the card of the copy of what My files marked into the folder on screen.
    pub(super) fn begin_send(&mut self) {
        let Some((from, path, _)) = self.clip.clone() else { return self.say("Mark a file or folder of My files with Copy first.", false) };
        if from != "own" {
            return self.say("Copy to server takes files of My files: mark one there with Copy first.", false);
        }
        if self.pending.is_some() || self.question.is_some() {
            return self.say("Answer the question that is waiting first.", false);
        }
        let (place, dir) = self.here();
        let dir = dir.trim_matches('/').to_string();
        match self.send_ask(&place, &dir, &path) {
            Ok((files, text)) => {
                self.pending = Some(Pending::Send { place, dir, files, text });
                self.note = None;
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(super) fn answer_send(&mut self, place: &str, dir: &str, files: &[SendFile], yes: bool) {
        if !yes {
            return self.say("Nothing was copied: you said no.", true);
        }
        match self.start_send(place, dir, files) {
            Ok(w) => self.say(w, true),
            Err(e) => self.say(e, false),
        }
    }

    fn start_send(&mut self, place: &str, dir: &str, files: &[SendFile]) -> Result<String, String> {
        let ids = self.places.ready(place).map_err(|e| e.sentence())?.send_start(dir, files).map_err(|e| e.sentence())?;
        let n = files.len();
        let total = files.iter().map(|f| f.size).sum();
        self.send = Some(SendRun { place: place.to_string(), ids, done: 0, total });
        Ok(format!("Copying {n} file{} to the server: they are in the core's transfer queue.", if n == 1 { "" } else { "s" }))
    }

    /// The chat tool: the tool's own approval is the person's yes for this one copy.
    pub(super) fn tool_copy_to_place(&mut self, place: &str, path: &str, dir: &str) -> Result<String, String> {
        let dir = dir.trim_matches('/');
        let (files, _card) = self.send_ask(place, dir, path)?;
        let (n, bytes) = (files.len(), files.iter().map(|f| f.size).sum::<u64>());
        self.start_send(place, dir, &files)?;
        Ok(format!("Copying {n} file{} ({}) to {}: files of the same name on the server are replaced; the core logs the approval and the result. It runs in the Files window.", if n == 1 { "" } else { "s" }, super::drive2::mb(bytes), self.place_label(place)))
    }

    /// The chat tool that only says the warning card (nothing is queued or logged, no card is left on the screen).
    pub(super) fn tool_copy_card(&mut self, place: &str, path: &str, dir: &str) -> Result<String, String> {
        let (_files, card) = self.send_ask(place, dir.trim_matches('/'), path)?;
        Ok(card)
    }

    /// A tick: how far the queue is; the end is said once (the place logs the result).
    pub(super) fn step_send(&mut self) {
        let Some(mut r) = self.send.take() else { return };
        let st = self.places.ready(&r.place).ok().and_then(|c| c.send_state(&r.ids));
        let Some(st) = st else {
            return self.say("The core's queue lost the copy: look in the Remote files app.", false);
        };
        match st.end {
            None => {
                r.done = st.done;
                r.total = st.total.max(r.total);
                self.send = Some(r);
            }
            Some(Ok(w)) => self.say(w, true),
            Some(Err(e)) => self.say(format!("The copy did not finish: {e}"), false),
        }
    }
}
