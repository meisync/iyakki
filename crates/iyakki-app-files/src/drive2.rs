//! The second round of Google Drive in the one Files app (F-SDK-9950a, b, d, F-SDK-9978a): rename and move inside a place (a typed name, a card that asks first, a read-only place refusing in
//! words before any card), Reconnect with its card, a download of any size in pieces into a local sink with progress, and the sentence of an empty top. It is the `impl FilesApp` of those
//! parts, in its own file so `lib.rs` stays the app's frame. Nothing here reaches a network or a token: a place does that. HOW to remove: delete this file, `download.rs`, `drive2_tests.rs` and
//! the lines in `lib.rs` that name them.

use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::{join, parent};
use iyakki_ui_sdk::places::plain_path;

use super::download::{Download, LocalSink};
use super::{transfer, FilesApp, Pending, PlaceChange};

/// "9.0 MB", "420 KB" or "12 bytes": a size the person reads on a card.
pub(super) fn mb(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / f64::from(1 << 20))
    } else if n >= 1 << 10 {
        format!("{} KB", n >> 10)
    } else {
        format!("{n} bytes")
    }
}

impl FilesApp {
    /// F-SDK-9950b: the host gives the app the place big downloads go to (the person's chosen local folder); without it there is no Download button.
    pub fn with_local_sink(mut self, s: Box<dyn LocalSink>) -> FilesApp {
        self.sink = Some(s);
        self
    }

    /// The text typed so far while the person types the new name of an entry (`None` when no name is being typed).
    pub fn renaming(&self) -> Option<String> {
        self.rename.as_ref().map(|r| r.2.clone())
    }

    /// (bytes held, bytes in all) of the download that runs.
    pub fn download_progress(&self) -> Option<(u64, u64)> {
        self.download.as_ref().map(Download::progress)
    }

    fn place_label(&self, id: &str) -> String {
        self.places.list().into_iter().find(|p| p.id == id).map_or_else(|| id.to_string(), |p| p.name)
    }

    // ---- rename and move inside a place (F-SDK-9950a) -----------------------------------------------------------------------------------------------------------

    /// The Rename button: the picked entry of a place that renames. A read-only place refuses here, in words, before a field opens.
    pub(super) fn begin_rename(&mut self) {
        let Some((place, path)) = self.selection() else { return self.say("Pick a file or folder first.", false) };
        if place == transfer::OWN || !self.places.renames(&place) {
            return self.say("Rename the files of My files in their own list; this place cannot rename.", false);
        }
        if let Err(e) = self.places.allows_changes(&place) {
            return self.say(e.sentence(), false);
        }
        self.rename = Some((place, path, String::new()));
        self.note = None;
    }

    /// Keys and text while the new name is typed: Enter asks the card, Esc leaves. Everything else is swallowed.
    pub(super) fn rename_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Text(t) => {
                if let Some(r) = self.rename.as_mut() {
                    r.2.push_str(t);
                }
            }
            UiEvent::Key(UiKey::Char(c)) => {
                if let Some(r) = self.rename.as_mut() {
                    r.2.push(*c);
                }
            }
            UiEvent::Key(UiKey::Backspace) => {
                if let Some(r) = self.rename.as_mut() {
                    r.2.pop();
                }
            }
            UiEvent::Key(UiKey::Esc) => self.rename = None,
            UiEvent::Key(UiKey::Enter) => self.finish_rename(),
            _ => {}
        }
    }

    fn finish_rename(&mut self) {
        let Some((place, path, text)) = self.rename.clone() else { return };
        let new_name = text.trim().to_string();
        if new_name.is_empty() {
            return self.say("Type the new name first, then press Enter (Esc leaves).", false);
        }
        if new_name.contains('/') || !plain_path(&new_name) {
            return self.say("A new name is one plain name: no slash and no .. in it.", false);
        }
        if path.rsplit('/').next() == Some(new_name.as_str()) {
            return self.say("That is the name it already has.", false);
        }
        self.rename = None;
        self.ask_change(&place, PlaceChange::Rename { path, new_name });
    }

    /// Put the card of a rename or a move on the screen. A place that may not be changed refuses first, so nobody is asked to agree to what will be refused.
    pub(super) fn ask_change(&mut self, place: &str, change: PlaceChange) {
        if self.pending.is_some() || self.question.is_some() {
            return self.say("Answer the question that is waiting first.", false);
        }
        if let Err(e) = self.places.allows_changes(place) {
            return self.say(e.sentence(), false);
        }
        let name = self.place_label(place);
        let text = match &change {
            PlaceChange::Rename { path, new_name } => format!("Rename {path} to {new_name} in {name}? Nothing else changes."),
            PlaceChange::Move { path, to } => format!("Move {path} to {to} in {name}? It is one change at the provider, not a copy and a delete."),
        };
        self.pending = Some(Pending::PlaceChange { place: place.to_string(), change, text });
        self.note = None;
    }

    pub(super) fn answer_place_change(&mut self, place: &str, change: &PlaceChange, yes: bool) {
        if !yes {
            return self.say("Nothing was changed: you said no.", true);
        }
        let r = match change {
            PlaceChange::Rename { path, new_name } => self.places.rename(place, path, new_name),
            PlaceChange::Move { path, to } => self.places.move_within(place, path, to),
        };
        match r {
            Ok(w) => {
                if matches!(change, PlaceChange::Move { .. }) {
                    self.clip = None;
                }
                self.say(w, true);
                self.refill();
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    /// Paste of a move inside one place that moves in one call: a card, then one change at the provider (never a copy and a delete).
    pub(super) fn paste_in_place(&mut self, place: &str, path: &str, dir: &str) {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        if parent(path) == dir {
            return self.say(format!("{name} is already in that folder."), false);
        }
        if dir == path || dir.starts_with(&format!("{path}/")) {
            return self.say("A folder cannot go into itself.", false);
        }
        match self.places.open(place, dir) {
            Ok(l) if l.entries.iter().any(|e| e.name == name) => return self.say(format!("There is already {name} in {}: nothing was moved.", self.place_label(place)), false),
            Err(e) => return self.say(e.sentence(), false),
            Ok(_) => {}
        }
        self.ask_change(place, PlaceChange::Move { path: path.to_string(), to: join(dir, &name) });
    }

    // ---- Reconnect (F-SDK-9950d) -------------------------------------------------------------------------------------------------------------------------------

    /// The Reconnect button: a card first; Yes takes the access back and starts the sign-in again.
    pub(super) fn begin_reconnect(&mut self) {
        let id = self.chosen().id;
        if self.sel == 0 || !self.places.connects(&id) {
            return self.say("This place is not signed in through a page, so there is nothing to reconnect.", false);
        }
        if self.pending.is_some() || self.question.is_some() {
            return self.say("Answer the question that is waiting first.", false);
        }
        let name = self.place_label(&id);
        self.pending = Some(Pending::Reconnect { place: id, text: format!("Reconnect {name}? The access is taken back at the provider and the saved sign-in is deleted, then a card asks before the provider's own page opens again for you to sign in. Nothing else changes.") });
        self.note = None;
    }

    pub(super) fn answer_reconnect(&mut self, place: &str, yes: bool) {
        if !yes {
            return self.say("Not reconnected: you said no.", true);
        }
        match self.places.remove(place) {
            Some(Ok(_)) => {
                self.signing = None;
                self.dir.clear();
                self.allow();
            }
            Some(Err(e)) => self.say(e.sentence(), false),
            None => self.say("This place has nothing to reconnect.", false),
        }
    }

    // ---- download (F-SDK-9950b) --------------------------------------------------------------------------------------------------------------------------------

    /// What a download of `path` of `place` would be: its size and how many bytes the sink already holds. Refuses in words.
    fn plan_download(&mut self, place: &str, path: &str) -> Result<(u64, u64), String> {
        if self.sink.is_none() {
            return Err("This window has no place to save big files, so nothing can be downloaded.".into());
        }
        if place == transfer::OWN {
            return Err("The files of My files are copied with Copy, not downloaded.".into());
        }
        if self.download.is_some() {
            return Err("A download is already running: wait for it to end.".into());
        }
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let entry = self.places.open(place, &parent(path)).map_err(|e| e.sentence())?.entries.into_iter().find(|e| e.name == name).ok_or_else(|| "That is not there.".to_string())?;
        if entry.is_dir {
            return Err(format!("{name} is a folder: pick a file to download."));
        }
        let held = self.sink.as_mut().map(|s| s.held(&name)).transpose()?.unwrap_or(0);
        if held > entry.size {
            return Err(format!("{name} is already in {} and is bigger than the one in the place: move it away first.", self.sink.as_ref().map(|s| s.label()).unwrap_or_default()));
        }
        Ok((entry.size, held))
    }

    /// The Download button: the card says what, from where, to where and how big, and whether it continues.
    pub(super) fn begin_download(&mut self) {
        let Some((place, path)) = self.selection() else { return self.say("Pick a file first.", false) };
        if self.pending.is_some() || self.question.is_some() {
            return self.say("Answer the question that is waiting first.", false);
        }
        match self.plan_download(&place, &path) {
            Ok((size, held)) => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                let label = self.sink.as_ref().map(|s| s.label()).unwrap_or_default();
                let more = if held > 0 { format!(" It continues from {} that are already there.", mb(held)) } else { String::new() };
                let text = format!("Download {name} ({}) from {} to {label}? It is read in pieces of at most 4 MB and checked at the end; if it stops, what arrived is kept and Download again goes on.{more}", mb(size), self.place_label(&place));
                self.pending = Some(Pending::Download { place, path, size, held, text });
                self.note = None;
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(super) fn answer_download(&mut self, place: &str, path: &str, size: u64, held: u64, yes: bool) {
        if !yes {
            return self.say("Nothing was downloaded: you said no.", true);
        }
        self.start_download(place, path, size, held);
    }

    fn start_download(&mut self, place: &str, path: &str, size: u64, held: u64) {
        let d = Download::new(place, path, size, held);
        self.say(format!("Downloading {}: {} of {}.", d.name, mb(held), mb(size)), true);
        self.download = Some(d);
    }

    /// The chat tool: the tool's own approval is the person's yes; the job then runs a piece per tick of the window.
    pub(super) fn tool_download(&mut self, place: &str, path: &str) -> Result<String, String> {
        let (size, held) = self.plan_download(place, path)?;
        let label = self.sink.as_ref().map(|s| s.label()).unwrap_or_default();
        self.start_download(place, path, size, held);
        let name = path.rsplit('/').next().unwrap_or(path);
        Ok(format!("Downloading {name} ({}) to {label}: it runs in the Files window, a piece at a time. Ask files_download_status for how far it is.", mb(size)))
    }

    pub(super) fn download_status(&self) -> String {
        match &self.download {
            Some(d) => {
                let (done, all) = d.progress();
                format!("Downloading {}: {} of {}.", d.name, mb(done), mb(all))
            }
            None => "No download is running.".into(),
        }
    }

    /// A tick: one range of the running download.
    pub(super) fn step_download(&mut self) {
        let Some(mut d) = self.download.take() else { return };
        let Some(sink) = self.sink.as_mut() else { return };
        match d.step(&mut self.places, sink.as_mut()) {
            Ok(None) => self.download = Some(d),
            Ok(Some(w)) => {
                self.say(format!("Downloaded {}. {w}", d.name), true);
            }
            Err(e) => self.say(format!("{e} What arrived is kept: press Download again to continue."), false),
        }
    }
}
