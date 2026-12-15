//! The RECORDER port (F-SDK-3605): record the person's voice into a saved recording, list the recordings, play, rename and delete them. A recording is a file in the person's
//! own folder, so the core owns the files, the microphone and the speaker: the app sends names and takes answers. Recording starts only when the person asks; a recording and a
//! dictation never run together (one microphone). [`MemRecorder`] is the in-memory port for tests and the preview: a made-up microphone, a clock the test moves, files that live
//! in memory, and a record of every ask. Clones share one state.

use std::cell::RefCell;
use std::rc::Rc;

/// A recording is ended by the port after this many seconds.
pub const MAX_RECORD_SECS: u32 = 300;
/// The longest name of a recording.
pub const MAX_NAME: usize = 80;

/// One saved recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    pub name: String,
    pub secs: u32,
}

/// What happened since the last poll.
#[derive(Clone, Debug, PartialEq)]
pub enum RecEvent {
    Level { level: f32, peak: f32, secs: u32 },
    /// The recording was saved under this name.
    Saved(String),
    /// The recording could not be saved: the sentence to show.
    Failed(String),
    /// This recording finished playing.
    PlayEnded(String),
}

pub trait RecorderPort {
    /// The Voice right and a microphone are there (`Err` is the sentence).
    fn ready(&mut self) -> Result<(), String>;
    /// The person's own act. The dictation may hold the microphone: refused in words.
    fn start(&mut self) -> Result<(), String>;
    /// Stop: the recording is saved (`Saved` comes with `poll`).
    fn stop(&mut self);
    fn recording(&mut self) -> bool;
    fn recordings(&mut self) -> Vec<Recording>;
    fn play(&mut self, name: &str) -> Result<(), String>;
    fn stop_play(&mut self);
    fn playing(&mut self) -> Option<String>;
    fn rename(&mut self, name: &str, to: &str) -> Result<(), String>;
    fn delete(&mut self, name: &str) -> Result<(), String>;
    fn poll(&mut self) -> Vec<RecEvent>;
}

struct Mem {
    files: Vec<Recording>,
    recording: bool,
    secs: u32,
    level: f32,
    peak: f32,
    playing: Option<String>,
    queue: Vec<RecEvent>,
    asked: Vec<String>,
    no_mic: bool,
    allowed: bool,
    held_by_dictation: bool,
    disk_full: bool,
    counter: usize,
}

#[derive(Clone)]
pub struct MemRecorder(Rc<RefCell<Mem>>);

impl Default for MemRecorder {
    fn default() -> Self {
        MemRecorder::new()
    }
}

impl MemRecorder {
    /// A microphone, the Voice right and two recordings already saved.
    pub fn new() -> MemRecorder {
        MemRecorder(Rc::new(RefCell::new(Mem { files: vec![Recording { name: "Meeting notes".into(), secs: 95 }, Recording { name: "Idea".into(), secs: 12 }], recording: false, secs: 0, level: 0.0, peak: 0.0, playing: None, queue: Vec::new(), asked: Vec::new(), no_mic: false, allowed: true, held_by_dictation: false, disk_full: false, counter: 0 })))
    }
    pub fn empty() -> MemRecorder {
        let m = MemRecorder::new();
        m.0.borrow_mut().files.clear();
        m
    }
    pub fn no_mic() -> MemRecorder {
        let m = MemRecorder::new();
        m.0.borrow_mut().no_mic = true;
        m
    }
    pub fn forbidden() -> MemRecorder {
        let m = MemRecorder::new();
        m.0.borrow_mut().allowed = false;
        m
    }
    pub fn hold_by_dictation(&self, on: bool) {
        self.0.borrow_mut().held_by_dictation = on;
    }
    /// The next save fails (no room).
    pub fn disk_full(&self, on: bool) {
        self.0.borrow_mut().disk_full = on;
    }
    pub fn hear(&self, level: f32) {
        self.0.borrow_mut().level = level;
    }
    pub fn elapse(&self, secs: u32) {
        let mut m = self.0.borrow_mut();
        if m.recording {
            m.secs += secs;
        }
    }
    /// The playing recording reaches its end.
    pub fn finish_play(&self) {
        let mut m = self.0.borrow_mut();
        if let Some(n) = m.playing.take() {
            m.queue.push(RecEvent::PlayEnded(n));
        }
    }
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }
    pub fn names(&self) -> Vec<String> {
        self.0.borrow().files.iter().map(|f| f.name.clone()).collect()
    }

    fn save(m: &mut Mem) {
        m.recording = false;
        if m.disk_full {
            m.queue.push(RecEvent::Failed("The recording could not be saved: there is no room left in your folder.".into()));
            return;
        }
        m.counter += 1;
        let name = format!("Recording {}", m.counter);
        let secs = m.secs.max(1);
        m.files.push(Recording { name: name.clone(), secs });
        m.queue.push(RecEvent::Saved(name));
    }
}

fn clean(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("A recording needs a name.".into());
    }
    if n.chars().count() > MAX_NAME {
        return Err(format!("A name holds at most {MAX_NAME} characters."));
    }
    if n.contains(['/', '\\']) || n.chars().any(char::is_control) || n == "." || n == ".." {
        return Err("A name cannot hold a slash or a control character.".into());
    }
    Ok(n.to_string())
}

impl RecorderPort for MemRecorder {
    fn ready(&mut self) -> Result<(), String> {
        let m = self.0.borrow();
        if !m.allowed {
            return Err("Your account does not include Voice.".into());
        }
        if m.no_mic {
            return Err("No microphone was found. Connect one, then press Record again.".into());
        }
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.ready()?;
        let mut m = self.0.borrow_mut();
        m.asked.push("start".into());
        if m.held_by_dictation {
            return Err("Dictate is using the microphone. Stop it first.".into());
        }
        if m.recording {
            return Err("It is already recording.".into());
        }
        m.playing = None;
        m.recording = true;
        m.secs = 0;
        m.peak = 0.0;
        Ok(())
    }
    fn stop(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("stop".into());
        if m.recording {
            MemRecorder::save(&mut m);
        }
    }
    fn recording(&mut self) -> bool {
        self.0.borrow().recording
    }
    fn recordings(&mut self) -> Vec<Recording> {
        self.0.borrow().files.clone()
    }
    fn play(&mut self, name: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("play {name}"));
        if m.recording {
            return Err("Stop recording before you play.".into());
        }
        if !m.files.iter().any(|f| f.name == name) {
            return Err("That recording is gone.".into());
        }
        m.playing = Some(name.to_string());
        Ok(())
    }
    fn stop_play(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("stop play".into());
        m.playing = None;
    }
    fn playing(&mut self) -> Option<String> {
        self.0.borrow().playing.clone()
    }
    fn rename(&mut self, name: &str, to: &str) -> Result<(), String> {
        let to = clean(to)?;
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("rename {name} to {to}"));
        if m.files.iter().any(|f| f.name == to && f.name != name) {
            return Err("A recording with that name is already there.".into());
        }
        let Some(f) = m.files.iter_mut().find(|f| f.name == name) else { return Err("That recording is gone.".into()) };
        f.name = to.clone();
        if m.playing.as_deref() == Some(name) {
            m.playing = Some(to);
        }
        Ok(())
    }
    fn delete(&mut self, name: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("delete {name}"));
        let Some(i) = m.files.iter().position(|f| f.name == name) else { return Err("That recording is gone.".into()) };
        m.files.remove(i);
        if m.playing.as_deref() == Some(name) {
            m.playing = None;
        }
        Ok(())
    }
    fn poll(&mut self) -> Vec<RecEvent> {
        let mut m = self.0.borrow_mut();
        if m.recording && m.secs >= MAX_RECORD_SECS {
            MemRecorder::save(&mut m);
        }
        let mut out = Vec::new();
        if m.recording {
            m.peak = m.peak.max(m.level);
            out.push(RecEvent::Level { level: m.level, peak: m.peak, secs: m.secs });
        }
        out.append(&mut m.queue);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_saved_on_stop_and_listed() {
        let mut p = MemRecorder::new();
        p.start().unwrap();
        p.hear(0.4);
        p.elapse(7);
        assert_eq!(p.poll(), vec![RecEvent::Level { level: 0.4, peak: 0.4, secs: 7 }]);
        p.stop();
        assert_eq!(p.poll(), vec![RecEvent::Saved("Recording 1".into())]);
        assert_eq!(p.recordings().last().unwrap(), &Recording { name: "Recording 1".into(), secs: 7 });
        assert!(!p.recording());
    }

    #[test]
    fn five_minutes_save_it_by_itself() {
        let mut p = MemRecorder::empty();
        p.start().unwrap();
        p.elapse(MAX_RECORD_SECS);
        assert!(matches!(p.poll().last(), Some(RecEvent::Saved(_))));
        assert!(!p.recording());
    }

    #[test]
    fn it_refuses_in_words() {
        assert!(MemRecorder::no_mic().start().unwrap_err().contains("No microphone"));
        assert!(MemRecorder::forbidden().start().unwrap_err().contains("Voice"));
        let mut p = MemRecorder::new();
        p.hold_by_dictation(true);
        assert!(p.start().unwrap_err().contains("Dictate"));
        p.hold_by_dictation(false);
        p.start().unwrap();
        assert!(p.start().unwrap_err().contains("already"));
        assert!(p.play("Idea").unwrap_err().contains("Stop recording"));
        p.disk_full(true);
        p.stop();
        assert!(matches!(&p.poll()[0], RecEvent::Failed(e) if e.contains("no room")));
    }

    #[test]
    fn play_rename_and_delete_keep_the_names_straight() {
        let mut p = MemRecorder::new();
        p.play("Idea").unwrap();
        assert_eq!(p.playing().as_deref(), Some("Idea"));
        p.rename("Idea", "Plan").unwrap();
        assert_eq!(p.playing().as_deref(), Some("Plan"));
        assert!(p.rename("Plan", "Meeting notes").unwrap_err().contains("already"));
        assert!(p.rename("Plan", "a/b").is_err() && p.rename("Plan", "  ").is_err() && p.rename("Nope", "x").is_err());
        p.finish_play();
        assert_eq!(p.poll(), vec![RecEvent::PlayEnded("Plan".into())]);
        p.play("Plan").unwrap();
        p.delete("Plan").unwrap();
        assert!(p.playing().is_none() && p.delete("Plan").is_err() && p.play("Plan").is_err());
        assert_eq!(p.names(), vec!["Meeting notes".to_string()]);
    }
}
