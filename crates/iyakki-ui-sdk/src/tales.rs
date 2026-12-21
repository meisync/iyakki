//! The TALES port, the WRITE AND LISTEN slice: what an SDK app needs to write a story from an idea, keep it in the person's library, open it again, read it aloud and
//! make a PDF of it, and nothing else. The app never opens a file, calls a model, starts a speech engine or opens the sound output (the core rule): it is handed a
//! [`TalesPort`], and the port is the core's. The port knows who is signed in, picks the writing model (the person's choice in Settings), judges the account's
//! rights, writes the audit lines and says when text would go to a machine the person has not agreed to yet; the app asks, shows the card and tells the port the answer.
//!
//! The story, its options and the library entry are the model crate's own types (`iyakki-story-model`, plain data), so the older tile and this app share them.
//! The older TALES tile's other areas (pictures and picture models, chat revisions with versions, saved audio, external coding agents, the model chooser, the
//! hints read from the idea) are the row F-SDK-1101, not part of this port yet.
//!
//! [`MemTales`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app and reads every
//! call (`calls()`) and audit line (`audit()`); `type_out()` and `finish_write()` move a story being written on, and `step()` moves the reading on by one sentence, so
//! no clock and no model are needed.

use std::cell::RefCell;
use std::rc::Rc;

pub use crate::voice::{pieces, words_in, Consent, ReadState, Reading, VoiceChoice, SPEED_MAX, SPEED_MIN};
pub use iyakki_story_model::{parse_story, Audience, Block, Genre, Length, PictureMode, Story, StoryEntry, StoryOptions, Tone, LANGUAGES, MAX_TOPIC};

/// How a story being written stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Writing {
    Idle,
    /// The model is writing: what has come so far (the last paragraph may be unfinished, in `partial`).
    Working(Story),
    /// The story is complete (it is not saved until the person says so).
    Done(Story),
    /// It stopped: the sentence to show.
    Failed(String),
}

/// A suggestion read out of the idea: the kind of option, what it would set, and the words of the idea it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    /// `Length`, `Language`, `Kind` or `Tone`.
    pub kind: String,
    /// The label of the choice it would set.
    pub value: String,
    pub said: String,
}

/// A writing model the person may choose: an ordinary one or an external coding agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub label: String,
    /// An external coding agent (it runs outside the system and is told so).
    pub agent: bool,
}

/// What the person keeps about how stories are handled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    /// A story is kept in the library as soon as it is written.
    pub autosave: bool,
    /// A story is read aloud as soon as it is written.
    pub read_when_written: bool,
}

/// One earlier text of a saved story (the text before a change).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// 1 is the oldest.
    pub n: usize,
    /// What the person asked for when this text was replaced.
    pub request: String,
    pub words: usize,
}

/// One picture of a story.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureInfo {
    pub n: usize,
    pub caption: String,
    /// `pending`, `drawn` or `failed`.
    pub state: String,
    /// The picture model that drew it, or `built-in` for the cartoon composer.
    pub model: String,
}

/// The sentences a port refuses the later additions with.
/// What the person reads when no writing model is set up anywhere: one sentence that says where to go (the Tales app also offers a button that opens it).
pub const NO_MODEL_YET: &str = "No chat model is set up yet. Choose one in Settings > Models.";
pub const NO_MODELS: &str = "This computer has no other writing model to choose.";
pub const NO_VOICES: &str = "This computer offers no reading voice to choose from.";
pub const NO_PREFS: &str = "These choices cannot be kept here.";
pub const NO_REVISE: &str = "This version of Tales cannot change a saved story.";
pub const NO_PICTURES: &str = "This version of Tales cannot draw pictures.";
pub const NO_AUDIO: &str = "This story has no saved sound to play.";
/// The longest request to change a story.
pub const MAX_REQUEST: usize = 4000;

/// What the TALES app asks of the rest of the system.
pub trait TalesPort {
    /// The person's rights include writing and reading stories (the port writes the audit line of a refusal).
    fn allowed(&mut self) -> bool;
    /// The saved stories, newest first.
    fn library(&mut self) -> Vec<StoryEntry>;
    /// A saved story opened: its entry and its text.
    fn open(&mut self, id: &str) -> Result<(StoryEntry, Story), String>;
    fn set_favourite(&mut self, id: &str, on: bool) -> Result<(), String>;
    /// Remove a story with what belongs to it.
    fn delete(&mut self, id: &str) -> Result<(), String>;
    /// Keep a story in the library: its entry.
    fn save(&mut self, story: &Story, opts: &StoryOptions) -> Result<StoryEntry, String>;
    /// The story as a PDF kept beside the story (the answer carries its full path): what to tell them.
    fn pdf(&mut self, id: &str) -> Result<String, String>;

    /// A writing model is set up (`Err` is the sentence that says what to do).
    fn write_ready(&mut self) -> Result<(), String>;
    /// Start writing a story (the options are already checked): the model gets no tools.
    fn write_start(&mut self, opts: &StoryOptions) -> Result<(), String>;
    fn write_state(&mut self) -> Writing;
    /// Stop writing; what came so far stays.
    fn write_stop(&mut self);

    /// Is there a sound output to play on? `Err` is the sentence to show.
    fn sound_output(&mut self) -> Result<(), String>;
    /// The card to show before the story is read, when its text would go to a machine the person has not agreed to (`None`: nothing to ask).
    fn consent(&mut self) -> Option<Consent>;
    /// The person said yes to sending text to this machine.
    fn allow_server(&mut self, server: &str) -> Result<(), String>;
    /// Start reading `text` from sentence `from`: how many sentences there are, or why it could not (the port audits it).
    fn read_start(&mut self, text: &str, from: usize) -> Result<usize, String>;
    fn read_state(&mut self) -> ReadState;
    fn read_pause(&mut self);
    fn read_resume(&mut self);
    fn read_stop(&mut self);

    // ---- the later additions (F-SDK-1101): each refuses or answers empty by default, so an older port keeps working.
    /// Suggestions read out of the idea (a length, a language, a kind, a tone), which the app shows as chips the person may remove.
    fn hints(&mut self, _idea: &str) -> Vec<Hint> {
        Vec::new()
    }
    /// The writing models the person may choose from.
    fn models(&mut self) -> Vec<Model> {
        Vec::new()
    }
    /// The id of the model in use.
    fn model(&mut self) -> String {
        String::new()
    }
    fn set_model(&mut self, _id: &str) -> Result<(), String> {
        Err(NO_MODELS.into())
    }
    fn prefs(&mut self) -> Prefs {
        Prefs::default()
    }
    fn set_prefs(&mut self, _p: &Prefs) -> Result<(), String> {
        Err(NO_PREFS.into())
    }
    /// Change a saved story as asked: it starts the writing model (progress through `write_state`, which ends in `Done` with the new text, already kept as the
    /// story; the old text becomes a version).
    fn revise(&mut self, _id: &str, _request: &str) -> Result<(), String> {
        Err(NO_REVISE.into())
    }
    /// The earlier texts of a saved story, oldest first.
    fn versions(&mut self, _id: &str) -> Vec<Version> {
        Vec::new()
    }
    /// Go back to version `n`: the text now becomes a version itself, so going back can be undone. Returns the story.
    fn restore(&mut self, _id: &str, _n: usize) -> Result<Story, String> {
        Err(NO_REVISE.into())
    }
    fn pictures(&mut self, _id: &str) -> Vec<PictureInfo> {
        Vec::new()
    }
    /// Draw the pictures of a saved story (the port picks the picture model or the built-in composer): what to tell the person.
    fn pictures_make(&mut self, _id: &str) -> Result<String, String> {
        Err(NO_PICTURES.into())
    }
    fn picture_redraw(&mut self, _id: &str, _n: usize) -> Result<String, String> {
        Err(NO_PICTURES.into())
    }
    /// The picture itself (F-SDK-3111) as pixels the page can draw: picture `n` of a saved story, already decoded and no larger than the SDK's image limit. The
    /// port does the decoding (the app holds no decoder); `None` for a port that cannot show pictures, a picture that is not drawn yet or bytes it cannot read, and the
    /// page then shows the caption line only. To remove: delete this method, the Mem field and the app's `pic_images`.
    fn picture_image(&mut self, _id: &str, _n: usize) -> Option<crate::canvas::Image> {
        None
    }
    /// Play the sound saved with a story (it is read through `read_state` like a reading).
    fn audio_play(&mut self, _id: &str) -> Result<(), String> {
        Err(NO_AUDIO.into())
    }
    /// F-SDK-3111: what was done with the pictures of a saved story, one plain line each, oldest first (made, redrawn, failed and why). A port that keeps no log gives none
    /// and the page shows no section. To remove: this method, the Mem field and the app's `pic_log`.
    fn picture_log(&mut self, _id: &str) -> Vec<String> {
        Vec::new()
    }
    /// F-SDK-9970: the reading voices the person may choose from (a port that offers none shows no voice or speed chip).
    fn read_voices(&mut self) -> Vec<VoiceChoice> {
        Vec::new()
    }
    /// The id of the voice the reading uses now.
    fn read_voice(&mut self) -> String {
        String::new()
    }
    fn set_read_voice(&mut self, _id: &str) -> Result<(), String> {
        Err(NO_VOICES.into())
    }
    /// The speed the reading uses now (1.0 is the voice's own).
    fn read_speed(&mut self) -> f32 {
        1.0
    }
    fn set_read_speed(&mut self, _speed: f32) -> Result<(), String> {
        Err(NO_VOICES.into())
    }
    /// How loud the sound being played is now, 0 to 1 (the level bars); a port that cannot tell says 0.
    fn read_level(&mut self) -> f32 {
        0.0
    }
}

/// The text a story is read from: the title, then every heading and paragraph, one to a line.
pub fn reading_text(story: &Story) -> String {
    story.units().join("\n")
}

struct Job {
    chars: Vec<char>,
    word: usize,
    ranges: Vec<(usize, usize)>,
    at: usize,
    paused: bool,
}

struct Mem {
    allowed: bool,
    ready: Result<(), String>,
    output: Result<(), String>,
    library: Vec<(StoryEntry, Story)>,
    next_id: u32,
    remote: Option<(String, String)>,
    agreed: bool,
    calls: Vec<String>,
    audit: Vec<(String, String)>,
    writing: Writing,
    /// What the pretend model writes, a paragraph at a time.
    script: Vec<Block>,
    shown: usize,
    job: Option<Job>,
    timed: bool,
    done: bool,
    failed: Option<String>,
    more: More,
}

/// What the later additions keep in memory.
struct More {
    models: Vec<Model>,
    model: String,
    prefs: Prefs,
    versions: Vec<(String, Vec<(String, Story)>)>,
    pictures: Vec<(String, Vec<PictureInfo>)>,
    audio: Vec<String>,
    /// What was done with the pictures of each story, in order (F-SDK-3111).
    pic_log: Vec<(String, Vec<String>)>,
    /// The Mem port hands a small picture over for every picture that is drawn (off unless a test asks, so the lines-only pages stay as they were).
    show_images: bool,
    /// F-SDK-9970: the voices the port offers (none unless a test says so), the one in use, its speed and the sound level.
    voices: Vec<VoiceChoice>,
    voice: String,
    speed: f32,
    level: f32,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemTales(Rc<RefCell<Mem>>);

fn entry(id: &str, title: &str, genre: &str, words: usize, favourite: bool) -> StoryEntry {
    StoryEntry { id: id.into(), title: title.into(), created: 1_700_000_000, favourite, topic: title.into(), audience: "kids".into(), genre: genre.into(), length: "short".into(), language: "English".into(), tone: "calm".into(), characters: String::new(), words, has_audio: false, pictures: 0 }
}

fn story(title: &str, paras: &[&str]) -> Story {
    Story { title: title.into(), blocks: paras.iter().map(|p| Block::Para((*p).into())).collect(), partial: String::new() }
}

fn story_of(blocks: &[Block]) -> Story {
    let mut st = Story::default();
    for b in blocks {
        match b {
            Block::Heading(t) if st.title.is_empty() => st.title = t.clone(),
            other => st.blocks.push(other.clone()),
        }
    }
    st
}

impl MemTales {
    /// Two saved stories, a writing model that is ready, a sound output, a voice that needs no yes, and the right to write.
    pub fn demo() -> MemTales {
        let a = story("The Little Lantern", &["Once a small lantern lived on a hill. It was afraid of the dark.", "One night a moth came and sat on its glass. They became friends."]);
        let b = story("The Brave Teapot", &["A teapot wanted to see the sea. It rolled off the shelf and out of the door."]);
        MemTales(Rc::new(RefCell::new(Mem {
            allowed: true,
            ready: Ok(()),
            output: Ok(()),
            library: vec![(entry("the-little-lantern", "The Little Lantern", "bedtime", a.words(), true), a), (entry("the-brave-teapot", "The Brave Teapot", "adventure", b.words(), false), b)],
            next_id: 1,
            remote: Some(("speech.example.net".into(), "The story you read would be sent to speech.example.net, another machine, to be turned into sound.".into())),
            agreed: true,
            calls: Vec::new(),
            audit: Vec::new(),
            writing: Writing::Idle,
            script: vec![Block::Heading("The Moon Boat".into()), Block::Para("A boy found a boat made of moonlight. He stepped in and it floated up.".into()), Block::Para("Far above the roofs he met a sleepy owl. They sailed on until morning.".into())],
            shown: 0,
            job: None,
            timed: false,
            done: false,
            failed: None,
            more: More {
                models: vec![Model { id: "built-in".into(), label: "Built-in writing model".into(), agent: false }, Model { id: "agent-code".into(), label: "A coding agent".into(), agent: true }],
                model: "built-in".into(),
                prefs: Prefs::default(),
                versions: Vec::new(),
                pictures: Vec::new(),
                audio: Vec::new(),
                pic_log: Vec::new(),
                show_images: false,
                voices: Vec::new(),
                voice: String::new(),
                speed: 1.0,
                level: 0.0,
            },
        })))
    }

    /// An account with no stories yet.
    pub fn empty_library() -> MemTales {
        let m = MemTales::demo();
        m.s().library.clear();
        m
    }

    /// A voice on a server that needs a yes before the story is read.
    pub fn needs_consent() -> MemTales {
        let m = MemTales::demo();
        m.s().agreed = false;
        m
    }

    fn s(&self) -> std::cell::RefMut<'_, Mem> {
        self.0.borrow_mut()
    }

    /// Say that a saved story has sound saved with it.
    /// Let the port hand over a small picture for each drawn picture (F-SDK-3111).
    pub fn show_picture_images(&self) {
        self.s().more.show_images = true;
    }

    pub fn set_has_audio(&self, id: &str) {
        let mut s = self.s();
        s.more.audio.push(id.to_string());
        if let Some((e, _)) = s.library.iter_mut().find(|(e, _)| e.id == id) {
            e.has_audio = true;
        }
    }

    /// F-SDK-9970: offer these reading voices (id, label, has a speed control); the first is in use.
    pub fn set_voices(&self, voices: &[(&str, &str, bool)]) {
        let mut s = self.s();
        s.more.voices = voices.iter().map(|(id, label, speed)| VoiceChoice { id: (*id).into(), label: (*label).into(), source: if *speed { "this computer".into() } else { "a server".into() }, takes_speed: *speed }).collect();
        s.more.voice = voices.first().map(|v| v.0.to_string()).unwrap_or_default();
    }

    /// F-SDK-9970: the sound level the port reports.
    pub fn set_level(&self, level: f32) {
        self.s().more.level = level;
    }

    /// KI-45504: a writing model that was stored earlier and is no longer in the list (the port keeps it as it is).
    pub fn set_stored_model(&self, id: &str) {
        self.s().more.model = id.into();
    }
    pub fn set_allowed(&self, on: bool) {
        self.s().allowed = on;
    }
    pub fn set_ready(&self, r: Result<(), &str>) {
        self.s().ready = r.map_err(str::to_string);
    }
    pub fn set_output(&self, r: Result<(), &str>) {
        self.s().output = r.map_err(str::to_string);
    }
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    pub fn stored(&self) -> Vec<String> {
        self.0.borrow().library.iter().map(|(e, _)| e.id.clone()).collect()
    }
    pub fn agreed(&self) -> bool {
        self.0.borrow().agreed
    }

    /// The pretend model writes the next paragraph.
    pub fn type_out(&self) {
        let mut s = self.s();
        if !matches!(s.writing, Writing::Working(_)) {
            return;
        }
        s.shown = (s.shown + 1).min(s.script.len());
        let st = story_of(&s.script[..s.shown]);
        s.writing = Writing::Working(st);
    }

    /// The pretend model is done.
    pub fn finish_write(&self) {
        let mut s = self.s();
        let st = story_of(&s.script);
        s.writing = Writing::Done(st);
    }

    pub fn fail_write(&self, why: &str) {
        self.s().writing = Writing::Failed(why.into());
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
                    j.word >= crate::voice::words_in(&j.chars, j.ranges[j.at]).len()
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

    /// The reading stops by itself with this sentence.
    pub fn fail_read(&self, why: &str) {
        let mut s = self.s();
        s.job = None;
        s.failed = Some(why.into());
    }
}

impl TalesPort for MemTales {
    fn allowed(&mut self) -> bool {
        let mut s = self.s();
        if !s.allowed {
            s.audit.push(("tales.denied".into(), "use".into()));
        }
        s.allowed
    }

    fn library(&mut self) -> Vec<StoryEntry> {
        self.s().library.iter().map(|(e, _)| e.clone()).collect()
    }

    fn open(&mut self, id: &str) -> Result<(StoryEntry, Story), String> {
        self.s().library.iter().find(|(e, _)| e.id == id).cloned().ok_or_else(|| format!("The story \"{id}\" could not be opened."))
    }

    fn set_favourite(&mut self, id: &str, on: bool) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push(format!("favourite {id} {on}"));
        let e = s.library.iter_mut().find(|(e, _)| e.id == id).ok_or("That story is not in the library.")?;
        e.0.favourite = on;
        Ok(())
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push(format!("delete {id}"));
        let n = s.library.len();
        s.library.retain(|(e, _)| e.id != id);
        if s.library.len() == n {
            return Err("That story is not in the library.".into());
        }
        // what was kept with the story goes with it, as the shell's story folder does
        s.more.versions.retain(|(k, _)| k != id);
        s.more.pictures.retain(|(k, _)| k != id);
        s.more.audio.retain(|k| k != id);
        s.audit.push(("story.delete".into(), id.into()));
        Ok(())
    }

    fn save(&mut self, story: &Story, opts: &StoryOptions) -> Result<StoryEntry, String> {
        let mut s = self.s();
        if story.blocks.is_empty() {
            return Err("There is no story to save yet.".into());
        }
        let id = format!("story-{}", s.next_id);
        s.next_id += 1;
        let mut e = entry(&id, &story.title, opts.genre.id(), story.words(), false);
        e.audience = opts.audience.id().into();
        e.language = opts.language.clone();
        s.calls.push(format!("save {id}"));
        s.audit.push(("story.save".into(), id));
        s.library.insert(0, (e.clone(), story.clone()));
        Ok(e)
    }

    fn pdf(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.s();
        s.calls.push(format!("pdf {id}"));
        if !s.library.iter().any(|(e, _)| e.id == id) {
            return Err("Save the story first, then make the PDF.".into());
        }
        s.audit.push(("story.pdf".into(), id.into()));
        Ok(format!("Saved Downloads/{id}.pdf"))
    }

    fn write_ready(&mut self) -> Result<(), String> {
        self.s().ready.clone()
    }

    fn write_start(&mut self, opts: &StoryOptions) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push(format!("write_start {} {} {} {} {} chars", opts.audience.id(), opts.genre.id(), opts.length.id(), opts.language, opts.topic.chars().count()));
        s.audit.push(("story.create".into(), format!("{} {} {} {}", opts.audience.id(), opts.genre.id(), opts.length.id(), opts.language)));
        s.shown = 0;
        s.writing = Writing::Working(Story::default());
        Ok(())
    }

    fn write_state(&mut self) -> Writing {
        self.0.borrow().writing.clone()
    }

    fn write_stop(&mut self) {
        let mut s = self.s();
        s.calls.push("write_stop".into());
        if let Writing::Working(st) = s.writing.clone() {
            s.writing = if st.blocks.is_empty() { Writing::Idle } else { Writing::Done(st) };
        }
    }

    fn sound_output(&mut self) -> Result<(), String> {
        self.s().output.clone()
    }

    fn consent(&mut self) -> Option<Consent> {
        let s = self.s();
        match (&s.remote, s.agreed) {
            (Some((server, text)), false) => Some(Consent { server: server.clone(), text: text.clone() }),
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

    fn read_start(&mut self, text: &str, from: usize) -> Result<usize, String> {
        let mut s = self.s();
        s.calls.push(format!("read_start {} chars from {from}", text.chars().count()));
        let ranges = pieces(text);
        if ranges.is_empty() {
            return Err("There is nothing to say in this story.".into());
        }
        let n = ranges.len();
        s.audit.push(("story.read".into(), format!("{} characters", text.chars().count())));
        s.job = Some(Job { chars: text.chars().collect(), word: 0, ranges, at: from.min(n - 1), paused: false });
        s.done = false;
        s.failed = None;
        Ok(n)
    }

    fn read_state(&mut self) -> ReadState {
        let s = self.0.borrow();
        if let Some(j) = &s.job {
            return ReadState { status: if j.paused { Reading::Paused } else { Reading::Playing }, chunk: j.at, chunks: j.ranges.len(), fraction: j.at as f32 / j.ranges.len() as f32, range: j.ranges[j.at], word: if s.timed { crate::voice::words_in(&j.chars, j.ranges[j.at]).get(j.word).copied() } else { None } };
        }
        if let Some(e) = &s.failed {
            return ReadState { status: Reading::Failed(e.clone()), ..ReadState::idle() };
        }
        if s.done {
            return ReadState { status: Reading::Done, fraction: 1.0, ..ReadState::idle() };
        }
        ReadState::idle()
    }

    fn read_voices(&mut self) -> Vec<VoiceChoice> {
        self.s().more.voices.clone()
    }

    fn read_voice(&mut self) -> String {
        self.s().more.voice.clone()
    }

    fn set_read_voice(&mut self, id: &str) -> Result<(), String> {
        let mut s = self.s();
        if !s.more.voices.iter().any(|v| v.id == id) {
            return Err(NO_VOICES.into());
        }
        s.calls.push(format!("set_voice {id}"));
        s.more.voice = id.into();
        Ok(())
    }

    fn read_speed(&mut self) -> f32 {
        self.s().more.speed
    }

    fn set_read_speed(&mut self, speed: f32) -> Result<(), String> {
        let mut s = self.s();
        if s.more.voices.is_empty() {
            return Err(NO_VOICES.into());
        }
        s.calls.push(format!("set_speed {speed:.2}"));
        s.more.speed = speed;
        Ok(())
    }

    fn read_level(&mut self) -> f32 {
        self.s().more.level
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

    fn hints(&mut self, idea: &str) -> Vec<Hint> {
        let lower = idea.to_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let first = |label: &str| label.to_lowercase().split([' ', '\u{b7}']).next().unwrap_or("").to_string();
        let mut v = Vec::new();
        for w in &words {
            if let Some(l) = Length::ALL.iter().find(|l| first(l.label()) == *w) {
                v.push(Hint { kind: "Length".into(), value: l.label().into(), said: (*w).into() });
                break;
            }
        }
        for w in &words {
            if let Some(l) = LANGUAGES.iter().find(|l| l.eq_ignore_ascii_case(w)) {
                v.push(Hint { kind: "Language".into(), value: (*l).into(), said: (*w).into() });
                break;
            }
        }
        for w in &words {
            if let Some(g) = Genre::ALL.iter().find(|g| first(g.label()) == *w) {
                v.push(Hint { kind: "Kind".into(), value: g.label().into(), said: (*w).into() });
                break;
            }
        }
        for w in &words {
            if let Some(t) = Tone::ALL.iter().find(|t| first(t.label()) == *w) {
                v.push(Hint { kind: "Tone".into(), value: t.label().into(), said: (*w).into() });
                break;
            }
        }
        v
    }

    fn models(&mut self) -> Vec<Model> {
        self.s().more.models.clone()
    }

    fn model(&mut self) -> String {
        self.s().more.model.clone()
    }

    fn set_model(&mut self, id: &str) -> Result<(), String> {
        let mut s = self.s();
        if !s.more.models.iter().any(|m| m.id == id) {
            return Err(format!("There is no writing model \"{id}\"."));
        }
        s.calls.push(format!("model {id}"));
        s.audit.push(("tales.model".into(), id.into()));
        s.more.model = id.into();
        Ok(())
    }

    fn prefs(&mut self) -> Prefs {
        self.s().more.prefs.clone()
    }

    fn set_prefs(&mut self, p: &Prefs) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push(format!("prefs {} {}", p.autosave, p.read_when_written));
        s.more.prefs = p.clone();
        Ok(())
    }

    fn revise(&mut self, id: &str, request: &str) -> Result<(), String> {
        let mut s = self.s();
        if request.trim().is_empty() {
            return Err("Say what should change.".into());
        }
        if request.chars().count() > MAX_REQUEST {
            return Err(format!("A request is at most {MAX_REQUEST} characters."));
        }
        if let Err(e) = s.ready.clone() {
            return Err(e);
        }
        let Some(i) = s.library.iter().position(|(e, _)| e.id == id) else { return Err(format!("The story \"{id}\" could not be opened.")) };
        s.calls.push(format!("revise {id}"));
        s.audit.push(("tales.revise".into(), id.into()));
        let old = s.library[i].1.clone();
        let mut new = old.clone();
        new.blocks.push(Block::Para(format!("(Changed: {}.)", request.trim().trim_end_matches('.'))));
        match s.more.versions.iter_mut().find(|(k, _)| k == id) {
            Some((_, v)) => v.push((request.trim().into(), old)),
            None => s.more.versions.push((id.into(), vec![(request.trim().into(), old)])),
        }
        s.library[i].0.words = new.words();
        s.library[i].1 = new.clone();
        s.writing = Writing::Done(new);
        Ok(())
    }

    fn versions(&mut self, id: &str) -> Vec<Version> {
        let s = self.s();
        s.more.versions.iter().find(|(k, _)| k == id).map(|(_, v)| v.iter().enumerate().map(|(i, (r, st))| Version { n: i + 1, request: r.clone(), words: st.words() }).collect()).unwrap_or_default()
    }

    fn restore(&mut self, id: &str, n: usize) -> Result<Story, String> {
        let mut s = self.s();
        let Some(i) = s.library.iter().position(|(e, _)| e.id == id) else { return Err(format!("The story \"{id}\" could not be opened.")) };
        let Some(vi) = s.more.versions.iter().position(|(k, _)| k == id) else { return Err("This story has no earlier version.".into()) };
        let Some((_, back)) = s.more.versions[vi].1.get(n.wrapping_sub(1)).cloned() else { return Err(format!("There is no version {n}.")) };
        let now = s.library[i].1.clone();
        s.more.versions[vi].1.push(("went back".into(), now));
        s.library[i].0.words = back.words();
        s.library[i].1 = back.clone();
        s.calls.push(format!("restore {id} {n}"));
        Ok(back)
    }

    fn pictures(&mut self, id: &str) -> Vec<PictureInfo> {
        self.s().more.pictures.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    fn pictures_make(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.s();
        let Some(i) = s.library.iter().position(|(e, _)| e.id == id) else { return Err(format!("The story \"{id}\" could not be opened.")) };
        if s.more.pictures.iter().any(|(k, v)| k == id && !v.is_empty()) {
            return Err("This story has its pictures already; redraw one of them.".into());
        }
        let paras: Vec<String> = s.library[i].1.blocks.iter().filter(|b| matches!(b, Block::Para(_))).map(|b| b.text().chars().take(40).collect()).collect();
        if paras.is_empty() {
            return Err("There is nothing in the story to draw.".into());
        }
        let pics: Vec<PictureInfo> = paras.iter().take(4).enumerate().map(|(k, c)| PictureInfo { n: k + 1, caption: c.clone(), state: "drawn".into(), model: "built-in".into() }).collect();
        let n = pics.len();
        s.library[i].0.pictures = n;
        s.more.pictures.push((id.into(), pics));
        s.calls.push(format!("pictures {id}"));
        s.more.pic_log.push((id.into(), vec![format!("Drew {n} pictures.")]));
        Ok(format!("Drew {n} pictures."))
    }

    fn picture_redraw(&mut self, id: &str, n: usize) -> Result<String, String> {
        let mut s = self.s();
        let Some((_, v)) = s.more.pictures.iter_mut().find(|(k, _)| k == id) else { return Err("This story has no pictures yet.".into()) };
        let Some(p) = v.iter_mut().find(|p| p.n == n) else { return Err(format!("There is no picture {n}.")) };
        p.state = "drawn".into();
        s.calls.push(format!("redraw {id} {n}"));
        match s.more.pic_log.iter_mut().find(|(k, _)| k == id) {
            Some((_, v)) => v.push(format!("Drew picture {n} again.")),
            None => s.more.pic_log.push((id.into(), vec![format!("Drew picture {n} again.")])),
        }
        Ok(format!("Drew picture {n} again."))
    }

    fn picture_log(&mut self, id: &str) -> Vec<String> {
        self.s().more.pic_log.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    fn picture_image(&mut self, id: &str, n: usize) -> Option<crate::canvas::Image> {
        let mut s = self.s();
        s.calls.push(format!("picture_image {id} {n}"));
        if !s.more.show_images || !s.more.pictures.iter().any(|(k, v)| k == id && v.iter().any(|p| p.n == n && p.state == "drawn")) {
            return None;
        }
        // 8 by 4 pixels, a different shade for each picture
        let shade = (n as u8).wrapping_mul(60);
        let data: Vec<u8> = (0..8 * 4).flat_map(|_| [shade, 120, 200, 255]).collect();
        Some(crate::canvas::Image { format: crate::canvas::ImageFormat::Rgba, width: 8, height: 4, seq: n as u64, data: std::sync::Arc::new(data) })
    }

    fn audio_play(&mut self, id: &str) -> Result<(), String> {
        let (has, text) = {
            let s = self.s();
            match s.library.iter().find(|(e, _)| e.id == id) {
                Some((e, st)) => (e.has_audio, reading_text(st)),
                None => return Err(format!("The story \"{id}\" could not be opened.")),
            }
        };
        if !has {
            return Err(NO_AUDIO.into());
        }
        self.read_start(&text, 0).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_keeps_a_saved_story_and_removes_a_deleted_one() {
        let mut m = MemTales::demo();
        assert_eq!(m.library().len(), 2);
        let st = story("A Tale", &["One. Two."]);
        let e = m.save(&st, &StoryOptions::default()).unwrap();
        assert_eq!(m.library()[0].id, e.id, "newest first");
        assert_eq!(m.open(&e.id).unwrap().1.title, "A Tale");
        m.set_favourite(&e.id, true).unwrap();
        assert!(m.library()[0].favourite);
        m.delete(&e.id).unwrap();
        assert!(m.open(&e.id).is_err() && m.delete(&e.id).is_err());
        assert!(m.save(&Story::default(), &StoryOptions::default()).is_err(), "an empty story is not kept");
    }

    #[test]
    fn a_story_is_written_paragraph_by_paragraph_and_stopped_with_what_came() {
        let mut m = MemTales::demo();
        m.write_start(&StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert_eq!(m.write_state(), Writing::Working(Story::default()));
        m.type_out();
        m.type_out();
        match m.write_state() {
            Writing::Working(s) => assert_eq!((s.title.as_str(), s.blocks.len()), ("The Moon Boat", 1)),
            other => panic!("{other:?}"),
        }
        m.write_stop();
        assert!(matches!(m.write_state(), Writing::Done(s) if s.blocks.len() == 1));
    }

    #[test]
    fn a_story_is_read_sentence_by_sentence_and_the_server_voice_asks_once() {
        let mut m = MemTales::needs_consent();
        let c = m.consent().unwrap();
        m.allow_server(&c.server).unwrap();
        assert!(m.consent().is_none() && m.agreed());
        let text = reading_text(&story("T", &["One. Two."]));
        assert_eq!(m.read_start(&text, 0), Ok(3));
        m.step();
        m.read_pause();
        m.step();
        assert_eq!((m.read_state().chunk, m.read_state().status), (1, Reading::Paused));
        m.read_resume();
        m.step();
        m.step();
        assert_eq!(m.read_state().status, Reading::Done);
        assert!(m.read_start("...", 0).is_err());
    }

    #[test]
    fn hints_are_read_out_of_the_idea_and_nothing_is_invented() {
        let mut m = MemTales::demo();
        let h = m.hints("A long funny story in Tamil about a fox");
        let kinds: Vec<&str> = h.iter().map(|x| x.kind.as_str()).collect();
        assert!(kinds.contains(&"Length") && kinds.contains(&"Language"), "{h:?}");
        assert_eq!(h.iter().find(|x| x.kind == "Language").unwrap().value, "Tamil");
        assert!(m.hints("a fox").is_empty());
    }

    #[test]
    fn the_model_and_the_preferences_are_chosen_and_kept_and_an_unknown_model_is_refused() {
        let mut m = MemTales::demo();
        assert_eq!(m.model(), "built-in");
        assert!(m.models().iter().any(|x| x.agent));
        m.set_model("agent-code").unwrap();
        assert_eq!(m.model(), "agent-code");
        assert_eq!(m.set_model("nope").unwrap_err(), "There is no writing model \"nope\".");
        assert!(m.audit().iter().any(|(a, d)| a == "tales.model" && d == "agent-code"));
        m.set_prefs(&Prefs { autosave: true, read_when_written: false }).unwrap();
        assert!(m.prefs().autosave && !m.prefs().read_when_written);
    }

    #[test]
    fn a_saved_story_is_changed_keeps_the_old_text_as_a_version_and_can_go_back() {
        let mut m = MemTales::demo();
        assert_eq!(m.revise("the-brave-teapot", "  ").unwrap_err(), "Say what should change.");
        assert!(m.revise("nope", "shorter").is_err());
        m.revise("the-brave-teapot", "make it shorter.").unwrap();
        assert!(matches!(m.write_state(), Writing::Done(s) if s.blocks.len() == 2));
        let v = m.versions("the-brave-teapot");
        assert_eq!((v.len(), v[0].n, v[0].request.as_str()), (1, 1, "make it shorter."));
        let back = m.restore("the-brave-teapot", 1).unwrap();
        assert_eq!(back.blocks.len(), 1);
        assert_eq!(m.versions("the-brave-teapot").len(), 2, "going back is a version too");
        assert_eq!(m.restore("the-brave-teapot", 9).unwrap_err(), "There is no version 9.");
        assert_eq!(m.restore("the-little-lantern", 1).unwrap_err(), "This story has no earlier version.");
    }

    #[test]
    fn pictures_are_drawn_once_and_redrawn_one_at_a_time() {
        let mut m = MemTales::demo();
        assert!(m.pictures("the-little-lantern").is_empty());
        assert_eq!(m.pictures_make("the-little-lantern").unwrap(), "Drew 2 pictures.");
        assert_eq!(m.pictures("the-little-lantern").len(), 2);
        assert!(m.pictures_make("the-little-lantern").unwrap_err().contains("already"));
        assert_eq!(m.picture_redraw("the-little-lantern", 2).unwrap(), "Drew picture 2 again.");
        assert_eq!(m.picture_redraw("the-little-lantern", 7).unwrap_err(), "There is no picture 7.");
        assert_eq!(m.library().iter().find(|e| e.id == "the-little-lantern").unwrap().pictures, 2);
    }

    #[test]
    fn a_deleted_story_leaves_no_versions_or_pictures_behind_and_the_others_keep_theirs() {
        let mut m = MemTales::demo();
        m.revise("the-brave-teapot", "make it shorter").unwrap();
        m.pictures_make("the-brave-teapot").unwrap();
        m.pictures_make("the-little-lantern").unwrap();
        m.set_has_audio("the-brave-teapot");
        m.delete("the-brave-teapot").unwrap();
        assert!(m.versions("the-brave-teapot").is_empty(), "the old texts of a deleted story are gone with it");
        assert!(m.pictures("the-brave-teapot").is_empty(), "so are its pictures and their captions");
        assert_eq!(m.audio_play("the-brave-teapot").unwrap_err(), "The story \"the-brave-teapot\" could not be opened.");
        assert_eq!(m.pictures("the-little-lantern").len(), 2, "another story keeps its pictures");
    }

    #[test]
    fn saved_sound_plays_only_when_the_story_has_some() {
        let mut m = MemTales::demo();
        assert_eq!(m.audio_play("the-brave-teapot").unwrap_err(), NO_AUDIO);
        m.set_has_audio("the-brave-teapot");
        m.audio_play("the-brave-teapot").unwrap();
        assert!(m.read_state().active());
    }

    #[test]
    fn a_port_that_knows_nothing_of_the_additions_refuses_in_words() {
        struct Old(MemTales);
        macro_rules! fwd {
            ($($f:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => { $(fn $f(&mut self, $($a: $t),*) -> $r { self.0.$f($($a),*) })* };
        }
        impl TalesPort for Old {
            fwd! {
                allowed() -> bool; library() -> Vec<StoryEntry>; open(id: &str) -> Result<(StoryEntry, Story), String>;
                set_favourite(id: &str, on: bool) -> Result<(), String>; delete(id: &str) -> Result<(), String>;
                save(story: &Story, opts: &StoryOptions) -> Result<StoryEntry, String>; pdf(id: &str) -> Result<String, String>;
                write_ready() -> Result<(), String>; write_start(opts: &StoryOptions) -> Result<(), String>; write_state() -> Writing; write_stop() -> ();
                sound_output() -> Result<(), String>; consent() -> Option<Consent>; allow_server(server: &str) -> Result<(), String>;
                read_start(text: &str, from: usize) -> Result<usize, String>; read_state() -> ReadState; read_pause() -> (); read_resume() -> (); read_stop() -> ();
            }
        }
        let mut o = Old(MemTales::demo());
        assert!(o.hints("long").is_empty() && o.models().is_empty() && o.versions("x").is_empty() && o.pictures("x").is_empty());
        assert_eq!(o.set_model("x").unwrap_err(), NO_MODELS);
        assert_eq!(o.set_prefs(&Prefs::default()).unwrap_err(), NO_PREFS);
        assert_eq!(o.revise("x", "y").unwrap_err(), NO_REVISE);
        assert_eq!(o.restore("x", 1).unwrap_err(), NO_REVISE);
        assert_eq!(o.pictures_make("x").unwrap_err(), NO_PICTURES);
        assert_eq!(o.picture_redraw("x", 1).unwrap_err(), NO_PICTURES);
        assert_eq!(o.audio_play("x").unwrap_err(), NO_AUDIO);
    }
}
