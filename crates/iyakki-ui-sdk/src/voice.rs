//! The VOICE port, READ ALOUD part: what an SDK app needs to read a text aloud with a reading voice, and nothing else. The app never opens the sound output,
//! never starts a speech engine and never talks to another machine (the core rule): it is handed a [`VoicePort`], and the port is the core's. The port knows who
//! is signed in, judges the person's voice right, writes the audit lines and says when text would go to a machine the person has not agreed to yet; the app
//! asks, shows the card and tells the port the answer.
//!
//! The older VOICE tile's other areas (dictation, the voice recorder, My IYAKKI, the wake phrase, the wording correction) need microphones, workers and the
//! assistant; they are the row F-SDK-1051, not part of this port yet.
//!
//! [`MemVoice`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app and reads
//! every call (`calls()`) and audit line (`audit()`); `step()` moves the reading on by one sentence, so no clock is needed.

use std::cell::RefCell;
use std::rc::Rc;

use crate::files::{DirListing, FilesError, FilesPort, MemFiles};

/// Speed moves in steps of this much, between [`SPEED_MIN`] and [`SPEED_MAX`] (the model crate's own limits).
pub const SPEED_STEP: f32 = 0.05;
pub const SPEED_MIN: f32 = 0.7;
pub const SPEED_MAX: f32 = 1.5;
/// READ ALOUD's own range (the same 50 to 200 percent as Settings > Voice and the engines' clamp), and its presets.
pub const READ_SPEED_MIN: f32 = 0.5;
pub const READ_SPEED_MAX: f32 = 2.0;
pub const SPEED_PRESETS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// The longest text the box takes (characters).
pub const MAX_TEXT: usize = 20_000;

/// A voice to read with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceChoice {
    /// Stable id (the choice is remembered by it).
    pub id: String,
    pub label: String,
    /// Where it comes from, for the list: "this computer", "a server".
    pub source: String,
    /// The voice has a speed control.
    pub takes_speed: bool,
}

/// What the text looks like (its language, from its letters) and, when the chosen voice cannot read that language, the sentence that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageNote {
    /// The language the text looks like ("Tamil").
    pub name: String,
    /// Why the chosen voice is the wrong one for it, else `None`.
    pub warning: Option<String>,
}

/// How the reading stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    Idle,
    /// Waiting for the next piece to be made.
    Buffering,
    Playing,
    Paused,
    /// Everything was read.
    Done,
    /// It stopped: the sentence to show.
    Failed(String),
}

/// What the player shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadState {
    pub status: Reading,
    /// The sentence being said (or the next), of `chunks`.
    pub chunk: usize,
    pub chunks: usize,
    /// How much has been read, 0 to 1.
    pub fraction: f32,
    /// The characters of the text that the sentence being said covers.
    pub range: (usize, usize),
    /// The characters of the word being said (inside `range`, same character offsets, never bytes), when the engine gives timing; `None` draws the sentence only.
    pub word: Option<(usize, usize)>,
}

impl ReadState {
    pub fn idle() -> ReadState {
        ReadState { status: Reading::Idle, chunk: 0, chunks: 0, fraction: 0.0, range: (0, 0), word: None }
    }

    /// The reading is going on (playing, waiting for a piece, or paused).
    pub fn active(&self) -> bool {
        matches!(self.status, Reading::Buffering | Reading::Playing | Reading::Paused)
    }
}

/// The card shown before text goes to a machine the person has not agreed to yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// The machine the text would go to.
    pub server: String,
    pub text: String,
}

/// What the VOICE app asks of the rest of the system.
pub trait VoicePort {
    /// The person's rights include Voice (the port writes the audit line of a refusal).
    fn allowed(&mut self) -> bool;
    /// The reading voices that can be used now (looked at again every two seconds).
    fn voices(&mut self) -> Vec<VoiceChoice>;
    /// Is there a sound output to play on? `Err` is the sentence to show.
    fn sound_output(&mut self) -> Result<(), String>;
    /// The card to show before `voice` reads, when the text would go to a machine the person has not agreed to (`None`: nothing to ask).
    fn consent(&mut self, voice: &str) -> Option<Consent>;
    /// The person said yes to sending text to this machine.
    fn allow_server(&mut self, server: &str) -> Result<(), String>;
    /// Start reading `text` with `voice` at `speed` from sentence `from`: how many sentences there are, or why it could not (the port audits it).
    fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String>;
    /// Where the reading stands.
    fn read_state(&mut self) -> ReadState;
    fn read_pause(&mut self);
    fn read_resume(&mut self);
    /// Stop reading.
    fn read_stop(&mut self);
    /// The reading speed saved in Settings > Voice (`None`: this host keeps none).
    fn saved_speed(&mut self) -> Option<f32> {
        None
    }
    /// Keep the reading speed in Settings > Voice (a host that keeps none does nothing; a person without the right to change settings keeps it for this run only).
    fn save_speed(&mut self, _speed: f32) {}
    /// The language the text looks like, and a warning when `voice` cannot read it (`None`: too little text to tell, or this host does not look).
    fn language_note(&mut self, _text: &str, _voice: &str) -> Option<LanguageNote> {
        None
    }
    /// The text on the person's clipboard (`None`: nothing there, or this host has no clipboard). Asked only when the person presses Paste.
    fn clipboard_paste(&mut self) -> Option<String> {
        None
    }
    /// F-SDK-9965: the door of the shell's file chooser, for opening ONE text file the person chooses into the box (`None`: this host has no chooser). The app never holds a files port: the
    /// view that wraps this door lists for the chooser only and gives the chosen file once.
    fn picker(&mut self) -> Option<Box<dyn crate::pickfile::PickerPort>> {
        None
    }
}

/// The sentences of a text: the character ranges of the pieces a voice reads one after the other (a piece ends at `.`, `!`, `?` or a line end; one with
/// no letter or digit in it is left out).
pub fn pieces(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in chars.iter().enumerate() {
        if matches!(c, '.' | '!' | '?' | '\n') || i + 1 == chars.len() {
            let end = i + 1;
            if chars[start..end].iter().any(|c| c.is_alphanumeric()) {
                out.push((start, end));
            }
            start = end;
        }
    }
    out
}

/// The words of the piece `range` of `text` (characters): runs of non-blank characters, without the marks around them. Offsets count characters, so Indic
/// letters with their vowel signs and emoji stay whole. Pure: the fakes and the tests use it, and a core that only has a sentence can too.
pub fn words_in(text: &[char], range: (usize, usize)) -> Vec<(usize, usize)> {
    let end = range.1.min(text.len());
    let edge = |c: char| c.is_ascii_punctuation() || matches!(c, '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}' | '\u{2026}' | '\u{2014}' | '\u{2013}' | '\u{3001}' | '\u{3002}' | '\u{0964}');
    let mut out = Vec::new();
    let mut i = range.0.min(end);
    while i < end {
        if text[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < end && !text[i].is_whitespace() {
            i += 1;
        }
        let (mut a, mut b) = (start, i);
        while a < b && edge(text[a]) {
            a += 1;
        }
        while b > a && edge(text[b - 1]) {
            b -= 1;
        }
        if a < b {
            out.push((a, b));
        }
    }
    out
}

struct Job {
    ranges: Vec<(usize, usize)>,
    at: usize,
    paused: bool,
    /// The text, and the word of the sentence being said (only when the fake has word timing on).
    chars: Vec<char>,
    word: usize,
}

impl Job {
    fn word_range(&self, timed: bool) -> Option<(usize, usize)> {
        timed.then(|| words_in(&self.chars, self.ranges[self.at]).get(self.word).copied()).flatten()
    }
}

struct Mem {
    allowed: bool,
    output: Result<(), String>,
    voices: Vec<VoiceChoice>,
    /// The voice that needs a yes before text goes to its server, and whether the person said yes.
    remote: Option<(String, String)>,
    agreed: bool,
    calls: Vec<String>,
    audit: Vec<(String, String)>,
    job: Option<Job>,
    /// The fake gives the word being said (a real engine without timing gives none).
    timed: bool,
    done: bool,
    failed: Option<String>,
    /// The voices that read English only (the language note warns for any other language).
    english_only: Vec<String>,
    clipboard: Option<String>,
    /// F-SDK-9965: the file the made-up chooser door holds for the app, and every path the app took (a test reads it to see that only a chosen file was read).
    ticket: Option<String>,
    picked_reads: Vec<String>,
    saved_speed: Option<f32>,
}

/// The files of the made-up computer, shared by the clones of one [`MemVoice`].
#[derive(Clone)]
pub(crate) struct SharedFiles(pub(crate) Rc<RefCell<MemFiles>>);

impl FilesPort for SharedFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.0.borrow_mut().list(dir)
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        self.0.borrow_mut().read_text(path, max)
    }
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemVoice(Rc<RefCell<Mem>>, SharedFiles);

/// The name of the script most of the letters of `text` are written in, for the made-up port (the real one is the core's): `None` below eight letters.
fn script_of(text: &str) -> Option<&'static str> {
    let letters: Vec<u32> = text.chars().filter(|c| c.is_alphabetic()).map(|c| c as u32).collect();
    if letters.len() < 8 {
        return None;
    }
    let n = |lo: u32, hi: u32| letters.iter().filter(|c| (lo..=hi).contains(c)).count();
    let share = |k: usize| k * 10 >= letters.len() * 3;
    Some(if share(n(0x0B80, 0x0BFF)) {
        "Tamil"
    } else if share(n(0x0400, 0x04FF)) {
        "Russian"
    } else if share(n(0x0900, 0x097F)) {
        "Hindi"
    } else {
        "English"
    })
}

fn voice(id: &str, label: &str, source: &str, takes_speed: bool) -> VoiceChoice {
    VoiceChoice { id: id.into(), label: label.into(), source: source.into(), takes_speed }
}

impl MemVoice {
    /// A voice on this computer that takes a speed, a voice on a server (which needs a yes first and has a fixed speed), a sound output and the right to read.
    pub fn demo() -> MemVoice {
        MemVoice(Rc::new(RefCell::new(Mem {
            allowed: true,
            output: Ok(()),
            voices: vec![voice("local", "Kokoro (this computer)", "this computer", true), voice("remote", "Studio voice (a server)", "a server", false)],
            remote: Some(("speech.example.net".into(), "The text you read would be sent to speech.example.net, another machine, to be turned into sound.".into())),
            agreed: false,
            calls: Vec::new(),
            audit: Vec::new(),
            job: None,
            timed: false,
            done: false,
            failed: None,
            english_only: vec!["local".into()],
            clipboard: None,
            ticket: None,
            picked_reads: Vec::new(),
            saved_speed: None,
        })), SharedFiles(Rc::new(RefCell::new(MemFiles::new()))))
    }

    /// A machine with no reading voice set up.
    pub fn no_voices() -> MemVoice {
        let m = MemVoice::demo();
        m.s().voices.clear();
        m
    }

    fn s(&self) -> std::cell::RefMut<'_, Mem> {
        self.0.borrow_mut()
    }

    /// What is on the made-up clipboard (`None`: nothing).
    pub fn set_clipboard(&self, text: Option<&str>) {
        self.s().clipboard = text.map(str::to_string);
    }
    /// Every path the app took through the chooser door, in order (F-SDK-9965).
    pub fn picked_reads(&self) -> Vec<String> {
        self.s().picked_reads.clone()
    }
    /// A text file on the made-up computer (a path of the person's home; the folders above it appear).
    pub fn put_file(&self, path: &str, text: &str) {
        self.1 .0.borrow_mut().put(path, text);
    }
    pub fn set_allowed(&self, on: bool) {
        self.s().allowed = on;
    }
    /// Tests: the speed Settings > Voice already holds.
    pub fn set_saved_speed(&self, v: Option<f32>) {
        self.s().saved_speed = v;
    }

    pub fn set_output(&self, r: Result<(), &str>) {
        self.s().output = r.map_err(str::to_string);
    }
    /// The reading stops by itself with this sentence.
    pub fn fail(&self, why: &str) {
        let mut s = self.s();
        s.job = None;
        s.failed = Some(why.into());
    }
    /// The fake gives the word being said (`true`) or only the sentence, as an engine without timing does (`false`, the default).
    pub fn set_word_timing(&self, on: bool) {
        self.s().timed = on;
    }
    /// The word being said ends: the next word of the sentence is said, or the next sentence starts. A paused reading does not move.
    pub fn step_word(&self) {
        let more = {
            let mut s = self.s();
            match s.job.as_mut() {
                Some(j) if !j.paused => {
                    j.word += 1;
                    j.word >= words_in(&j.chars, j.ranges[j.at]).len()
                }
                _ => false,
            }
        };
        if more {
            self.step();
        }
    }
    /// The sentence being said ends: the next one starts, or the reading is done.
    pub fn step(&self) {
        let mut s = self.s();
        let end = match s.job.as_mut() {
            Some(j) if !j.paused => {
                j.at += 1;
                j.word = 0;
                j.at >= j.ranges.len()
            }
            _ => false,
        };
        if end {
            s.job = None;
            s.done = true;
        }
    }
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    /// Has the person said yes to the server of the voice that needs it?
    pub fn agreed(&self) -> bool {
        self.0.borrow().agreed
    }
}

impl VoicePort for MemVoice {
    fn allowed(&mut self) -> bool {
        let mut s = self.s();
        if !s.allowed {
            s.audit.push(("voice.denied".into(), "read".into()));
        }
        s.allowed
    }

    fn voices(&mut self) -> Vec<VoiceChoice> {
        self.s().voices.clone()
    }

    fn sound_output(&mut self) -> Result<(), String> {
        self.s().output.clone()
    }

    fn consent(&mut self, voice: &str) -> Option<Consent> {
        let s = self.s();
        match (&s.remote, voice, s.agreed) {
            (Some((server, text)), "remote", false) => Some(Consent { server: server.clone(), text: text.clone() }),
            _ => None,
        }
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push(format!("allow_server {server}"));
        s.audit.push(("voice.remote_ok".into(), server.into()));
        s.agreed = true;
        Ok(())
    }

    fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String> {
        let mut s = self.s();
        s.calls.push(format!("read_start {} chars {voice} {speed:.2} from {from}", text.chars().count()));
        let ranges = pieces(text);
        if ranges.is_empty() {
            return Err("There is nothing to say in this text (only addresses or marks).".into());
        }
        let n = ranges.len();
        s.audit.push(("voice.read".into(), format!("{} characters with {voice}", text.chars().count())));
        s.job = Some(Job { ranges, at: from.min(n - 1), paused: false, chars: text.chars().collect(), word: 0 });
        s.done = false;
        s.failed = None;
        Ok(n)
    }

    fn saved_speed(&mut self) -> Option<f32> {
        self.s().saved_speed
    }

    fn save_speed(&mut self, speed: f32) {
        let mut s = self.s();
        s.calls.push(format!("save_speed {speed:.2}"));
        s.saved_speed = Some(speed);
    }

    fn read_state(&mut self) -> ReadState {
        let s = self.0.borrow();
        if let Some(j) = &s.job {
            return ReadState { status: if j.paused { Reading::Paused } else { Reading::Playing }, chunk: j.at, chunks: j.ranges.len(), fraction: j.at as f32 / j.ranges.len() as f32, range: j.ranges[j.at], word: j.word_range(s.timed) };
        }
        if let Some(e) = &s.failed {
            return ReadState { status: Reading::Failed(e.clone()), ..ReadState::idle() };
        }
        if s.done {
            return ReadState { status: Reading::Done, fraction: 1.0, ..ReadState::idle() };
        }
        ReadState::idle()
    }

    fn read_pause(&mut self) {
        let mut s = self.s();
        s.calls.push("read_pause".into());
        if let Some(j) = s.job.as_mut() {
            j.paused = true;
        }
    }

    fn read_resume(&mut self) {
        let mut s = self.s();
        s.calls.push("read_resume".into());
        if let Some(j) = s.job.as_mut() {
            j.paused = false;
        }
    }

    fn read_stop(&mut self) {
        let mut s = self.s();
        s.calls.push("read_stop".into());
        s.job = None;
        s.done = false;
    }

    fn language_note(&mut self, text: &str, voice: &str) -> Option<LanguageNote> {
        let name = script_of(text)?;
        let warning = (name != "English" && self.0.borrow().english_only.iter().any(|v| v == voice)).then(|| format!("This text looks like {name}. This voice reads English only: pick another voice for {name}."));
        Some(LanguageNote { name: name.to_string(), warning })
    }

    fn clipboard_paste(&mut self) -> Option<String> {
        self.0.borrow().clipboard.clone()
    }

    fn picker(&mut self) -> Option<Box<dyn crate::pickfile::PickerPort>> {
        Some(Box::new(MemDoor { mem: self.0.clone(), files: self.1.clone() }))
    }
}

/// The made-up chooser door: lists the made-up files, keeps one ticket and gives that file once (the real one is the core's `Files::pick_*`).
struct MemDoor {
    mem: Rc<RefCell<Mem>>,
    files: SharedFiles,
}

impl crate::pickfile::PickerPort for MemDoor {
    fn browse(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.files.list(dir)
    }
    fn grant(&mut self, path: &str) -> Result<crate::pickfile::PickedInfo, FilesError> {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let parent = crate::files::parent(path);
        let l = self.files.list(&parent)?;
        let e = l.entries.iter().find(|e| e.name == name && !e.is_dir).ok_or_else(|| FilesError::Refused("that is not a file you can hand over".into()))?;
        self.mem.borrow_mut().ticket = Some(path.to_string());
        Ok(crate::pickfile::PickedInfo { name, size: e.size })
    }
    fn waiting(&mut self) -> Option<crate::pickfile::PickedInfo> {
        let p = self.mem.borrow().ticket.clone()?;
        Some(crate::pickfile::PickedInfo { name: p.rsplit('/').next().unwrap_or(&p).to_string(), size: 0 })
    }
    fn take_text(&mut self, max: usize) -> Result<crate::pickfile::PickedText, FilesError> {
        let p = self.mem.borrow_mut().ticket.take().ok_or_else(|| FilesError::Refused("no file was chosen for this app (or it was taken already)".into()))?;
        self.mem.borrow_mut().picked_reads.push(p.clone());
        let text = self.files.read_text(&p, max)?;
        Ok(crate::pickfile::PickedText { name: p.rsplit('/').next().unwrap_or(&p).to_string(), text })
    }
    fn take_bytes(&mut self, max: usize) -> Result<crate::pickfile::PickedBytes, FilesError> {
        self.take_text(max).map(|t| crate::pickfile::PickedBytes { name: t.name, bytes: t.text.into_bytes() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_into_sentences_and_a_piece_without_a_letter_is_left_out() {
        assert_eq!(pieces("Hello there. How are you? Fine!"), vec![(0, 12), (12, 25), (25, 31)]);
        assert_eq!(pieces("...  ?!"), vec![]);
        assert_eq!(pieces("one\ntwo"), vec![(0, 4), (4, 7)]);
    }

    fn spoken(m: &mut MemVoice, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let w = m.read_state().word.expect("a word");
        chars[w.0..w.1].iter().collect()
    }

    // F-VOICE-04 (word highlight, test first): a reader that has timings gives the word being said, in characters of the text.
    #[test]
    fn a_reader_with_word_timing_gives_the_word_being_said_and_it_advances_word_by_word_into_the_next_sentence() {
        let text = "Hello, brave world. Next one!";
        let mut m = MemVoice::demo();
        m.set_word_timing(true);
        m.read_start(text, "local", 1.0, 0).unwrap();
        let said: Vec<String> = (0..4)
            .map(|_| {
                let w = spoken(&mut m, text);
                m.step_word();
                w
            })
            .collect();
        assert_eq!(said, ["Hello", "brave", "world", "Next"], "the marks around a word are not part of it; a sentence's last word moves on to the next sentence");
        assert_eq!(m.read_state().chunk, 1, "still in the second sentence");
        m.step_word();
        assert_eq!(m.read_state().status, Reading::Done);
        assert_eq!(m.read_state().word, None, "nothing is said after the end");
    }

    #[test]
    fn a_reader_without_timing_gives_the_sentence_only() {
        let mut m = MemVoice::demo();
        m.read_start("One two. Three.", "local", 1.0, 0).unwrap();
        assert_eq!(m.read_state().word, None);
        assert_eq!(m.read_state().range, (0, 8));
        m.step_word();
        assert_eq!(m.read_state().word, None, "still the sentence only after the clock moves");
    }

    #[test]
    fn a_paused_reading_keeps_its_word_and_resumes_from_it() {
        let text = "one two three.";
        let mut m = MemVoice::demo();
        m.set_word_timing(true);
        m.read_start(text, "local", 1.0, 0).unwrap();
        m.step_word();
        m.read_pause();
        let at = m.read_state().word;
        m.step_word();
        m.step_word();
        assert_eq!((m.read_state().word, m.read_state().status), (at, Reading::Paused), "paused: frozen");
        m.read_resume();
        m.step_word();
        assert_eq!(spoken(&mut m, text), "three");
    }

    #[test]
    fn word_offsets_count_characters_not_bytes_for_indic_text_and_emoji() {
        let text = "\u{0BA8}\u{0BAE}\u{0BB8}\u{0BCD}\u{0B95}\u{0BBE}\u{0BB0}\u{0BAE}\u{0BCD} \u{0B89}\u{0BB2}\u{0B95}\u{0BAE}\u{0BCD}\u{0964} \u{1F600} ok.";
        let chars: Vec<char> = text.chars().collect();
        let words = words_in(&chars, (0, chars.len()));
        let got: Vec<String> = words.iter().map(|(a, b)| chars[*a..*b].iter().collect()).collect();
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(words[0], (0, 9), "the first word is nine characters (and many more bytes)");
        assert_eq!(got[1].chars().last(), Some('\u{0BCD}'), "the danda after the second word is not part of it");
        assert_eq!(got[2], "\u{1F600}");
        assert_eq!(got[3], "ok");
        assert!(text.len() > chars.len() * 2, "the text really has multi-byte characters");
    }

    #[test]
    fn words_in_stays_inside_its_range_and_copes_with_blank_and_mark_only_text() {
        let chars: Vec<char> = "  ... -- \n".chars().collect();
        assert!(words_in(&chars, (0, 100)).is_empty());
        assert!(words_in(&[], (0, 5)).is_empty());
        let t: Vec<char> = "alpha beta gamma".chars().collect();
        assert_eq!(words_in(&t, (6, 10)), vec![(6, 10)]);
        assert_eq!(words_in(&t, (9, 3)), vec![], "a backwards range has no words");
    }

    #[test]
    fn the_memory_voice_reads_sentence_after_sentence_and_pauses_and_stops() {
        let mut m = MemVoice::demo();
        assert_eq!(m.read_start("One. Two. Three.", "local", 1.0, 0), Ok(3));
        assert_eq!((m.read_state().chunk, m.read_state().status), (0, Reading::Playing));
        m.step();
        assert_eq!(m.read_state().range, (4, 9));
        m.read_pause();
        m.step();
        assert_eq!((m.read_state().chunk, m.read_state().status), (1, Reading::Paused), "a paused reading does not move on");
        m.read_resume();
        m.step();
        m.step();
        assert_eq!(m.read_state().status, Reading::Done);
        assert_eq!(m.read_start("...", "local", 1.0, 0).unwrap_err(), "There is nothing to say in this text (only addresses or marks).");
        m.read_start("One. Two.", "local", 1.0, 0).unwrap();
        m.read_stop();
        assert_eq!(m.read_state().status, Reading::Idle);
    }

    #[test]
    fn the_server_voice_asks_once_and_a_denied_account_is_audited() {
        let mut m = MemVoice::demo();
        assert!(m.consent("local").is_none());
        let c = m.consent("remote").unwrap();
        assert_eq!(c.server, "speech.example.net");
        m.allow_server(&c.server).unwrap();
        assert!(m.consent("remote").is_none() && m.agreed());
        m.set_allowed(false);
        assert!(!m.allowed());
        assert_eq!(m.audit().last().unwrap().0, "voice.denied");
    }

    #[test]
    fn the_memory_port_notices_the_language_and_warns_only_for_a_voice_that_cannot_read_it() {
        let mut m = MemVoice::demo();
        let tamil = "\u{0B87}\u{0BA4}\u{0BC1} \u{0B92}\u{0BB0}\u{0BC1} \u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD} \u{0BB5}\u{0BBE}\u{0B95}\u{0BCD}\u{0B95}\u{0BBF}\u{0BAF}\u{0BAE}\u{0BCD}";
        let n = m.language_note(tamil, "local").unwrap();
        assert_eq!(n.name, "Tamil");
        assert!(n.warning.as_deref().unwrap().contains("reads English only"), "{n:?}");
        assert_eq!(m.language_note(tamil, "remote").unwrap().warning, None, "a voice that reads it is not warned about");
        let e = m.language_note("The sun is a star and it is hot.", "local").unwrap();
        assert_eq!((e.name.as_str(), e.warning), ("English", None));
        assert_eq!(m.language_note("Too few", "local"), None, "too few letters to tell");
    }

    #[test]
    fn the_memory_port_has_a_clipboard_and_files_a_test_can_fill() {
        let mut m = MemVoice::demo();
        assert_eq!(m.clipboard_paste(), None);
        m.set_clipboard(Some("Pasted."));
        assert_eq!(m.clipboard_paste().as_deref(), Some("Pasted."));
        m.put_file("Documents/a.txt", "One. Two.");
        let c = m.clone();
        c.put_file("Documents/b.txt", "More.");
        // F-SDK-9965: the port gives a chooser door, not a files port; a file is taken only after it was granted, once
        let mut door = m.picker().unwrap();
        assert!(door.take_text(100).is_err(), "nothing chosen yet");
        assert!(door.browse("Documents").unwrap().entries.iter().any(|e| e.name == "b.txt"), "a clone shares the files");
        door.grant("Documents/b.txt").unwrap();
        assert_eq!(door.take_text(100).unwrap().text, "More.");
        assert!(door.take_text(100).is_err(), "once");
        assert_eq!(m.picked_reads(), ["Documents/b.txt"]);
    }
}
