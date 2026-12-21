//! The `tales` domain of the browser tile host (F-SDK-1103): what the TALES tile (`iyakki-app-tales`, the wire is `iyakki_sdk_tile::tales`) asks of the core, answered
//! over the SDK's `TalesPort`: the person's story library, the writing model, reading aloud, pictures and the saved sound.
//!
//! The real port is [`ServicesTales`] (F-SDK-6001): the person's own story library (list, open, favourite, delete, keep, PDF) under their file rules and policy, the same
//! store the shell's `CoreTalesPort` and the chat's story tools use. Writing a story, reading it aloud and the pictures stay with the TALES app on the computer: each is
//! refused in words ([`TALES_AT_THE_COMPUTER`]) and listed in the new row F-SDK-9400 (writing is served since lane S3, F-SDK-9400: the machine's writing model, one card first). A machine with no port at all refuses each call in words as before.

use super::tiledomain::{lock, TileDomain};
use iyakki_ui_sdk::tales::TalesPort;
use std::sync::{Arc, Mutex};

/// Run one call of the tile on a port; the text is the JSON `CoreTales` decodes (`{"error": sentence}` is a refusal of the port).
pub fn call_on(port: &mut dyn TalesPort, method: &str, json: &str) -> Result<String, String> {
    iyakki_sdk_tile::tales::serve(port, method, json)
}

/// One person's TALES domain over a port.
pub struct TalesDomain(Mutex<Box<dyn TalesPort + Send>>);

impl TalesDomain {
    pub fn new(port: Box<dyn TalesPort + Send>) -> TalesDomain {
        TalesDomain(Mutex::new(port))
    }
}

impl TileDomain for TalesDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}


/// The sentence of a machine whose browser tile cannot write or read a story: the writing model, the voice and the pictures belong to the TALES app on the computer.
pub const TALES_AT_THE_COMPUTER: &str = "Writing, reading aloud and pictures of a story are done in the TALES app on the computer. Here you can read, keep, favourite and delete the stories that are saved.";

/// The person's own story library for the browser tile (F-SDK-6001): the same files the TALES app on the computer, the older tile and the chat's story tools keep, opened
/// under the person's file rules (`crate::storykit::open`). Every change (keep, delete, PDF) is one audit line by name, as the shell's `CoreTalesPort` writes it; a person
/// whose policy does not allow TALES gets an empty library and one `tales.denied` line. Writing, reading aloud and pictures are refused in words
/// ([`TALES_AT_THE_COMPUTER`]; new row F-SDK-9400). To remove: delete this type and its arm in `real.rs`; the browser then refuses every story call in words as before.
pub struct ServicesTales {
    store: iyakki_shared::story::StoryStore,
    policy: iyakki_sec::policy::Policy,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    now: fn() -> u64,
    /// F-SDK-9400: the writing model and the speech kit that says whether it is on this computer (or one the person agreed to). None: writing is refused in words.
    writer: Option<(Arc<dyn crate::chat::ChatBackend>, Arc<dyn iyakki_agent_api::SpeechKit>)>,
    run: Option<Arc<WriteRun>>,
    /// F-SDK-9400: the host's voice port that reads a story aloud on this computer. None: reading is refused in words.
    voice: Option<Box<dyn iyakki_ui_sdk::voice::VoicePort + Send>>,
    /// F-SDK-9400: the picture models of the machine. None: the pictures are the built-in cartoon only.
    pictures: Option<Arc<dyn iyakki_shared::story::modelpic::PictureMaker>>,
}

/// The picture models of the machine and what asks them, over the core's services (the usual screen's own call, `generate_image_traced`).
pub struct ServicesPictureMaker(pub Arc<crate::services::Services>);

impl iyakki_shared::story::modelpic::PictureMaker for ServicesPictureMaker {
    fn models(&self) -> Vec<(String, String)> {
        self.0.image_models()
    }
    fn make(&self, model: (&str, &str), prompt: &str, size: &str, params: &iyakki_shared::providers::ImageParams) -> Result<(Vec<u8>, u64), String> {
        match self.0.generate_image_traced(Some(model), prompt, size, params) {
            (Ok((_, _, bytes, _)), trace) => Ok((bytes, trace.ms)),
            (Err(e), _) => Err(e),
        }
    }
}

/// One story being written on a thread of its own: what has arrived so far, how it ended, and the person's stop.
#[derive(Default)]
struct WriteRun {
    raw: Mutex<String>,
    done: Mutex<Option<Result<String, String>>>,
    stop: std::sync::atomic::AtomicBool,
    /// A revision of a saved story: it is kept as the next version when the run ends, once (F-SDK-9400).
    revise: Mutex<Option<ReviseJob>>,
}

/// What a revision needs to be kept as a version.
struct ReviseJob {
    id: String,
    opts: iyakki_ui_sdk::tales::StoryOptions,
    request: String,
}

impl ServicesTales {
    pub fn new(store: iyakki_shared::story::StoryStore, policy: iyakki_sec::policy::Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, now: fn() -> u64) -> ServicesTales {
        ServicesTales { store, policy, audit, now, writer: None, run: None, voice: None, pictures: None }
    }

    /// F-SDK-9400: the same port able to write a story with this model. The topic is sent only to a model the speech kit says is on this computer or one the person agreed
    /// to (a model on another machine is agreed to once in the TALES app on the computer); the browser asks the person on a card before each start (`card_for`). Reading
    /// aloud and pictures stay at the computer. To remove: this method, the `writer` and `run` fields and the five `write_*` bodies (the trait's refusals come back).
    pub fn with_writer(mut self, chat: Arc<dyn crate::chat::ChatBackend>, kit: Arc<dyn iyakki_agent_api::SpeechKit>) -> ServicesTales {
        self.writer = Some((chat, kit));
        self
    }

    /// F-SDK-9400: the same port able to read a story aloud through the host's voice port (the person's voice right, the reading voice, the sound output and the consent
    /// card are the voice port's; the sound plays on this computer). To remove: this method, the `voice` field and the bodies of the `read_*`, `sound_output`, `consent`
    /// and `allow_server` calls (the trait's refusals come back).
    pub fn with_voice(mut self, voice: Box<dyn iyakki_ui_sdk::voice::VoicePort + Send>) -> ServicesTales {
        self.voice = Some(voice);
        self
    }

    /// F-SDK-9400: the same port able to draw the pictures with the picture models of the machine (the first of its models); a scene the model cannot draw is drawn by the built-in
    /// cartoon and the sentence says so. To remove: this method, the `pictures` field and its use in `pictures_make` and `picture_redraw`.
    pub fn with_picture_models(mut self, maker: Arc<dyn iyakki_shared::story::modelpic::PictureMaker>) -> ServicesTales {
        self.pictures = Some(maker);
        self
    }

    /// The first reading voice that can be used now, with the voice port.
    fn reading_voice(&mut self) -> Result<(&mut (dyn iyakki_ui_sdk::voice::VoicePort + Send), String), String> {
        let v = self.voice.as_mut().ok_or_else(|| TALES_AT_THE_COMPUTER.to_string())?;
        if !v.allowed() {
            return Err("Your account may not use the voice.".into());
        }
        let id = v.voices().into_iter().next().map(|c| c.id).ok_or("No reading voice is set up yet.")?;
        Ok((&mut **v, id))
    }

    /// The writing model when it may be used now, else the sentence.
    fn writing_model(&self) -> Result<Arc<dyn crate::chat::ChatBackend>, String> {
        let (chat, kit) = self.writer.as_ref().ok_or_else(|| TALES_AT_THE_COMPUTER.to_string())?;
        match kit.revise_target(&iyakki_shared::revise::Context::default()) {
            iyakki_shared::dictfix::Target::NoModel => Err("No chat model is set up. Choose one in Settings -> Models.".into()),
            iyakki_shared::dictfix::Target::NeedsConsent(..) => Err("The writing model is on another machine you have not agreed to yet. Agree to it once in the TALES app on the computer, then write here.".into()),
            iyakki_shared::dictfix::Target::Ready(_) => Ok(chat.clone()),
        }
    }

    /// Run the model on a thread of its own (no tools are ever passed: it can only write); `revise` says the result is a new version of a saved story.
    fn start_run(&mut self, chat: Arc<dyn crate::chat::ChatBackend>, msgs: Vec<iyakki_shared::chat::Message>, revise: Option<ReviseJob>) -> Result<(), String> {
        if let Some(r) = &self.run {
            r.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let run = Arc::new(WriteRun { revise: Mutex::new(revise), ..WriteRun::default() });
        let r = run.clone();
        std::thread::Builder::new()
            .name("iyakki-story".into())
            .spawn(move || {
                let out = chat
                    .complete_tools_stream(&msgs, &[], &mut |piece| {
                        if !piece.is_empty() {
                            r.raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_str(piece);
                        }
                        !r.stop.load(std::sync::atomic::Ordering::SeqCst)
                    })
                    .map(|t| t.text);
                *r.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(out);
            })
            .map_err(|e| format!("The story could not be started: {e}."))?;
        self.run = Some(run);
        Ok(())
    }

    /// Keep a finished revision as the next version, with the request in the conversation kept beside the story. The story as kept.
    fn keep_revision(&self, job: &ReviseJob, story: &iyakki_ui_sdk::tales::Story) -> Result<iyakki_ui_sdk::tales::Story, String> {
        let n = self.store.save_revision(&job.id, story, &job.opts)?;
        let mut chat = self.store.load_chat(&job.id).unwrap_or_default();
        chat.messages.push(iyakki_shared::chat::Message::user(job.request.clone()));
        chat.messages.push(iyakki_shared::chat::Message::assistant(format!("Version {n} is the story now.")));
        chat.version = n;
        self.store.save_chat(&job.id, &chat)?;
        (self.audit)("story.version", &format!("{} v{n}", job.id));
        self.store.load(&job.id).map(|d| d.story)
    }

    /// The requests that made each new version, oldest first.
    fn requests(&self, id: &str) -> Vec<String> {
        self.store.load_chat(id).unwrap_or_default().messages.iter().filter(|m| m.role == iyakki_shared::chat::Role::User).map(|m| m.content.clone()).collect()
    }

    /// The library, but only for a person whose policy allows TALES (every call asks, the refusal is audited once per call).
    fn gate(&self) -> Result<(), String> {
        if self.policy.allows_app(iyakki_sec::policy::App::Tales) {
            Ok(())
        } else {
            (self.audit)("tales.denied", "use");
            Err("Your account may not use TALES.".into())
        }
    }
}

/// The options a saved story was written with, as its entry kept them (the pictures are off here), for the PDF.
fn options_of(e: &iyakki_ui_sdk::tales::StoryEntry) -> iyakki_ui_sdk::tales::StoryOptions {
    use iyakki_ui_sdk::tales::{Audience, Genre, Length, PictureMode, StoryOptions, Tone};
    StoryOptions {
        topic: e.topic.clone(),
        audience: Audience::from_id(&e.audience).unwrap_or(Audience::Kids),
        genre: Genre::from_id(&e.genre).unwrap_or(Genre::Bedtime),
        length: Length::from_id(&e.length).unwrap_or(Length::Short),
        language: if e.language.is_empty() { "English".into() } else { e.language.clone() },
        tone: Tone::from_id(&e.tone).unwrap_or(Tone::Calm),
        characters: e.characters.clone(),
        pictures: PictureMode::Off,
        ..StoryOptions::default()
    }
}

impl TalesPort for ServicesTales {
    fn allowed(&mut self) -> bool {
        self.gate().is_ok()
    }

    fn library(&mut self) -> Vec<iyakki_ui_sdk::tales::StoryEntry> {
        if self.gate().is_err() {
            return Vec::new();
        }
        self.store.list()
    }

    fn open(&mut self, id: &str) -> Result<(iyakki_ui_sdk::tales::StoryEntry, iyakki_ui_sdk::tales::Story), String> {
        self.gate()?;
        self.store.load(id).map(|d| (d.entry, d.story))
    }

    fn set_favourite(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.gate()?;
        self.store.set_favourite(id, on)
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.gate()?;
        self.store.delete(id)?;
        (self.audit)("story.delete", id);
        Ok(())
    }

    fn save(&mut self, story: &iyakki_ui_sdk::tales::Story, opts: &iyakki_ui_sdk::tales::StoryOptions) -> Result<iyakki_ui_sdk::tales::StoryEntry, String> {
        self.gate()?;
        if story.blocks.is_empty() {
            return Err("There is no story to save yet.".into());
        }
        let e = self.store.save(story, opts, (self.now)())?;
        (self.audit)("story.save", &e.id);
        Ok(e)
    }

    fn pdf(&mut self, id: &str) -> Result<String, String> {
        self.gate()?;
        let doc = self.store.load(id)?;
        let made = crate::storypdf::story_pdf(&doc.story, &options_of(&doc.entry), &self.store.load_pictures(id), iyakki_pdf::PageSize::A4, None)?;
        let (_, replaced) = self.store.save_pdf(id, &made.bytes)?;
        (self.audit)("story.pdf", id);
        Ok(format!("Saved Stories/{id}/story.pdf ({} page{}){}.", made.pages, if made.pages == 1 { "" } else { "s" }, if replaced { "; the earlier copy was replaced" } else { "" }))
    }

    fn write_ready(&mut self) -> Result<(), String> {
        self.gate()?;
        self.writing_model().map(|_| ())
    }
    fn write_start(&mut self, opts: &iyakki_ui_sdk::tales::StoryOptions) -> Result<(), String> {
        self.gate()?;
        let chat = self.writing_model()?;
        let msgs = iyakki_shared::story::messages(opts)?;
        // the options by name and the LENGTH of the topic, never the topic itself (as the shell writes it)
        (self.audit)("story.create", &format!("{} {} {} {} pictures off topic {} chars model", opts.audience.id(), opts.genre.id(), opts.length.id(), opts.language, opts.topic.chars().count()));
        self.start_run(chat, msgs, None)
    }
    fn write_state(&mut self) -> iyakki_ui_sdk::tales::Writing {
        use iyakki_ui_sdk::tales::Writing;
        let Some(run) = self.run.clone() else { return Writing::Idle };
        let w = state_of(&run);
        // a revision is kept as the next version when it is over (once); a failed one says the story was not changed
        match &w {
            Writing::Working(_) | Writing::Idle => w,
            Writing::Done(st) => match run.revise.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
                Some(job) => match self.keep_revision(&job, st) {
                    Ok(kept) => Writing::Done(kept),
                    Err(e) => Writing::Failed(format!("The new version could not be saved: {e}")),
                },
                None => w,
            },
            Writing::Failed(e) => match run.revise.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
                Some(_) => Writing::Failed(format!("The story was not changed: {e}")),
                None => w,
            },
        }
    }
    fn revise(&mut self, id: &str, request: &str) -> Result<(), String> {
        self.gate()?;
        let chat = self.writing_model()?;
        if self.run.as_ref().is_some_and(|r| r.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_none()) {
            return Err("A story is being written now: wait until it is done, or stop it first.".into());
        }
        let doc = self.store.load(id)?;
        let mut opts = options_of(&doc.entry);
        // what the request says about the length, the language, the kind or the tone counts like the choices of the screen
        let h = iyakki_shared::story::parse_revision_hints(request);
        if let Some((l, _)) = h.length {
            opts.length = l;
        }
        if let Some((l, _)) = h.language {
            opts.language = l;
        }
        if let Some((g, _)) = h.genre {
            opts.genre = g;
        }
        if let Some((t, _)) = h.tone {
            opts.tone = t;
        }
        let msgs = iyakki_shared::story::revision_messages(&opts, &doc.story, &self.requests(id), request)?;
        // the story by name, never the request
        (self.audit)("story.revise", id);
        self.start_run(chat, msgs, Some(ReviseJob { id: id.to_string(), opts, request: request.trim().to_string() }))
    }
    fn versions(&mut self, id: &str) -> Vec<iyakki_ui_sdk::tales::Version> {
        if self.gate().is_err() {
            return Vec::new();
        }
        let requests = self.requests(id);
        (1..=self.store.versions(id))
            .map(|n| iyakki_ui_sdk::tales::Version { n: n as usize, request: requests.get(n as usize - 1).cloned().unwrap_or_default(), words: self.store.load_version(id, n).map(|d| d.story.words()).unwrap_or(0) })
            .collect()
    }
    fn restore(&mut self, id: &str, n: usize) -> Result<iyakki_ui_sdk::tales::Story, String> {
        self.gate()?;
        let doc = self.store.load_version(id, n as u32)?;
        let job = ReviseJob { id: id.to_string(), opts: options_of(&doc.entry), request: format!("Go back to version {n}") };
        self.keep_revision(&job, &doc.story)
    }
    fn write_stop(&mut self) {
        if let Some(r) = &self.run {
            r.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    fn pictures_make(&mut self, id: &str) -> Result<String, String> {
        self.gate()?;
        let chat = self.writing_model()?;
        let doc = self.store.load(id)?;
        let opts = cartoon_options(&doc.entry);
        let sheet = iyakki_shared::story::CharacterSheet::derive(&opts.topic, &opts.characters, &doc.story.units().join("\n\n"));
        let scenes = iyakki_shared::story::scenes(&doc.story, MAX_SCENES);
        if scenes.is_empty() {
            return Err("This story has no paragraphs to draw yet.".into());
        }
        let model = self.pictures.as_ref().and_then(|m| m.models().into_iter().next());
        let pair = self.pictures.as_ref().zip(model.as_ref()).map(|(m, name)| (name, &**m as &dyn iyakki_shared::story::modelpic::PictureMaker));
        let mut pics = Vec::new();
        let (mut by_model, mut failed) = (0usize, None::<String>);
        for sc in &scenes {
            let (pic, why) = iyakki_shared::story::modelpic::draw_one(&*chat, &doc.story, &opts, &sheet, sc, pair)?;
            by_model += usize::from(pic.mode == "image");
            failed = failed.or(why);
            pics.push(pic);
        }
        self.store.save_pictures(id, &pics)?;
        // the story by name, the count and the way, never its words
        (self.audit)("story.pictures", &format!("{id} {} {}", pics.len(), iyakki_shared::story::modelpic::way_of(pics.len(), by_model)));
        Ok(iyakki_shared::story::modelpic::said_after_drawing(pics.len(), by_model, model.as_ref().map(|m| m.1.as_str()), failed.as_deref()))
    }
    fn picture_redraw(&mut self, id: &str, n: usize) -> Result<String, String> {
        self.gate()?;
        let chat = self.writing_model()?;
        let doc = self.store.load(id)?;
        let mut pics = self.store.load_pictures(id);
        if n == 0 || n > pics.len() {
            return Err(format!("There is no picture {n} in this story."));
        }
        let opts = cartoon_options(&doc.entry);
        let sheet = iyakki_shared::story::CharacterSheet::derive(&opts.topic, &opts.characters, &doc.story.units().join("\n\n"));
        // the scene this picture shows: the one whose text it kept, else the one at its place
        let scenes = iyakki_shared::story::scenes(&doc.story, MAX_SCENES);
        let sc = scenes.iter().find(|s| s.text == pics[n - 1].scene_text).or_else(|| scenes.get(n - 1)).ok_or("This picture's scene is not in the story any more.")?;
        let model = self.pictures.as_ref().and_then(|m| m.models().into_iter().next());
        let pair = self.pictures.as_ref().zip(model.as_ref()).map(|(m, name)| (name, &**m as &dyn iyakki_shared::story::modelpic::PictureMaker));
        let (pic, why) = iyakki_shared::story::modelpic::draw_one(&*chat, &doc.story, &opts, &sheet, sc, pair)?;
        pics[n - 1] = pic;
        self.store.save_pictures(id, &pics)?;
        (self.audit)("story.picture.redraw", &format!("{id} {n}"));
        Ok(iyakki_shared::story::modelpic::said_after_redraw(n, model.as_ref().map(|m| m.1.as_str()), why.as_deref()))
    }
    fn pictures(&mut self, id: &str) -> Vec<iyakki_ui_sdk::tales::PictureInfo> {
        if self.gate().is_err() {
            return Vec::new();
        }
        self.store
            .load_pictures(id)
            .into_iter()
            .enumerate()
            .map(|(i, p)| iyakki_ui_sdk::tales::PictureInfo { n: i + 1, caption: if p.title.is_empty() { p.scene_text.clone() } else { p.title.clone() }, state: "drawn".into(), model: if p.model.is_empty() { "built-in".into() } else { p.model.clone() } })
            .collect()
    }
    /// F-SDK-9994: the kept bytes (a cartoon is SVG, a model's picture PNG or JPEG) decoded by the leaf decoder to straight RGBA no larger than 480 by 270, so the page needs no decoder
    /// and the picture is under the SDK's image limit. Bytes it cannot read, a picture that is not there and a person the policy does not allow give none. To remove: this method (the trait's default gives none).
    fn picture_image(&mut self, id: &str, n: usize) -> Option<iyakki_ui_sdk::canvas::Image> {
        self.gate().ok()?;
        let pics = self.store.load_pictures(id);
        let p = pics.get(n.checked_sub(1)?)?;
        let flat = iyakki_picdecode::lesson::flat_within(&p.bytes, 480.0, 270).ok()?;
        let img = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: flat.width, height: flat.height, seq: n as u64, data: Arc::new(flat.rgba) };
        img.check().ok()?;
        Some(img)
    }
    fn sound_output(&mut self) -> Result<(), String> {
        self.voice.as_mut().ok_or_else(|| TALES_AT_THE_COMPUTER.to_string())?.sound_output()
    }
    fn consent(&mut self) -> Option<iyakki_ui_sdk::tales::Consent> {
        let (v, id) = self.reading_voice().ok()?;
        v.consent(&id)
    }
    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        // a page never agrees for the person: that is done in VOICE at the computer
        Err("Agree to that in VOICE at the computer first.".into())
    }
    fn read_start(&mut self, text: &str, from: usize) -> Result<usize, String> {
        if text.trim().is_empty() {
            return Err("There is nothing to read.".into());
        }
        let n = text.chars().count();
        let audit = self.audit.clone();
        let (v, id) = self.reading_voice()?;
        if let Some(c) = v.consent(&id) {
            audit("voice.refused", "consent");
            return Err(format!("This voice sends the text to {}: agree to that in VOICE at the computer first.", c.server));
        }
        let pieces = v.read_start(text, &id, 1.0, from)?;
        // the call and the size, never the words
        audit("story.read", &format!("{n} characters"));
        Ok(pieces)
    }
    fn read_state(&mut self) -> iyakki_ui_sdk::tales::ReadState {
        self.voice.as_mut().map_or_else(iyakki_ui_sdk::tales::ReadState::idle, |v| v.read_state())
    }
    fn read_pause(&mut self) {
        if let Some(v) = self.voice.as_mut() {
            v.read_pause();
        }
    }
    fn read_resume(&mut self) {
        if let Some(v) = self.voice.as_mut() {
            v.read_resume();
        }
    }
    fn read_stop(&mut self) {
        if let Some(v) = self.voice.as_mut() {
            v.read_stop();
        }
    }
}

/// The most pictures one story gets (the usual screen's own limit for the built-in cartoon).
const MAX_SCENES: usize = 8;

/// The options a saved story was written with, drawn as the built-in cartoon (the pictures are made here only that way).
fn cartoon_options(e: &iyakki_ui_sdk::tales::StoryEntry) -> iyakki_ui_sdk::tales::StoryOptions {
    iyakki_ui_sdk::tales::StoryOptions { drawing: iyakki_shared::story::DrawingMode::Cartoon, ..options_of(e) }
}


/// How a run stands: the text so far, the finished story or why there is none.
fn state_of(run: &WriteRun) -> iyakki_ui_sdk::tales::Writing {
        use iyakki_ui_sdk::tales::{parse_story, Writing};
        let mut raw = run.raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let done = run.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let stopped = run.stop.load(std::sync::atomic::Ordering::SeqCst);
        match done {
            None if stopped => {
                let st = parse_story(&raw, true);
                if st.blocks.is_empty() { Writing::Idle } else { Writing::Done(st) }
            }
            None => Writing::Working(parse_story(&raw, false)),
            Some(r) => {
                if let Ok(full) = &r {
                    if !full.trim().is_empty() {
                        raw = full.clone();
                    }
                }
                let st = parse_story(&raw, true);
                match r {
                    _ if !st.blocks.is_empty() => Writing::Done(st),
                    Err(e) => Writing::Failed(e),
                    Ok(_) => Writing::Failed("The model returned no story. Try again, or choose another model (Settings -> Models).".into()),
                }
            }
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::tales::MemTales;
    use serde_json::Value;
    use crate::webservice::tiledomain::scripted::MemDomain;

    #[test]
    fn a_domain_over_a_made_up_port_lists_the_library_and_says_a_refusal_in_words_and_an_unknown_method_is_an_error() {
        let d = MemDomain::new(MemTales::demo, |p: &mut MemTales, _a, m, j| call_on(p, m, j));
        let audit = |_: &str, _: &str| {};
        let v: Value = serde_json::from_str(&d.call("library", "{}", &audit).unwrap()).unwrap();
        assert!(!v["stories"].as_array().unwrap().is_empty());
        let r: Value = serde_json::from_str(&d.call("open", r#"{"id":"zz"}"#, &audit).unwrap()).unwrap();
        assert!(r["error"].is_string());
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("library", "not json", &audit).is_err());
    }

    /// F-SDK-6001 (test first): the real port lists, opens, favours, deletes and keeps the person's own stories in their library (and audits the ones that change it),
    /// refuses what a person's policy does not allow, and says in words that writing and reading aloud are done in the TALES app on the computer.
    #[test]
    fn the_real_port_serves_the_persons_story_library_and_refuses_writing_in_words() {
        use iyakki_ui_sdk::tales::{parse_story, StoryOptions, TalesPort};
        let dir = crate::testdir::unique("iyakki-tales-port", "library");
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let policy = iyakki_sec::policy::Role::Admin.template();
        let store = crate::storykit::open_at(&policy, "amy", &dir, home);
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let mut p = ServicesTales::new(store, policy.clone(), audit.clone(), || 1_792_000_000);
        assert!(p.allowed());
        assert!(p.library().is_empty());
        let story = parse_story("# The Fox\n\nA fox ran home.\n\nIt was late.\n", true);
        let opts = StoryOptions { topic: "a fox".into(), ..StoryOptions::default() };
        let e = p.save(&story, &opts).unwrap();
        assert_eq!(e.title, "The Fox");
        assert_eq!(p.library().len(), 1);
        let (entry, opened) = p.open(&e.id).unwrap();
        assert_eq!((entry.id.as_str(), opened.title.as_str()), (e.id.as_str(), "The Fox"));
        p.set_favourite(&e.id, true).unwrap();
        assert!(p.library()[0].favourite);
        assert!(p.open("no-such-story").is_err());
        assert!(p.save(&parse_story("", true), &opts).is_err(), "no empty story is kept");
        // what the browser cannot do is said in words
        for e in [p.write_ready().unwrap_err(), p.write_start(&opts).unwrap_err(), p.sound_output().unwrap_err(), p.read_start("x", 0).unwrap_err()] {
            assert!(e.contains("TALES app on the computer"), "{e}");
        }
        assert_eq!(p.write_state(), iyakki_ui_sdk::tales::Writing::Idle);
        assert!(p.consent().is_none());
        p.delete(&e.id).unwrap();
        assert!(p.library().is_empty());
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("story.save") && said.contains("story.delete"), "{said}");
        // a person whose policy does not allow TALES gets nothing and the refusal is audited
        let mut none = iyakki_sec::policy::Role::Guest.template();
        none.apps.remove(&iyakki_sec::policy::App::Tales);
        let store2 = crate::storykit::open_at(&none, "gus", &dir, dir.join("home2"));
        let mut g = ServicesTales::new(store2, none, audit, || 1_792_000_000);
        assert!(!g.allowed());
        assert!(lines.lock().unwrap().join("|").contains("tales.denied"));
        // through the domain, as the browser asks
        let d = TalesDomain::new(Box::new(p));
        let a = |_: &str, _: &str| {};
        let v: Value = serde_json::from_str(&d.call("library", "{}", &a).unwrap()).unwrap();
        assert!(v["stories"].as_array().unwrap().is_empty());
    }

    /// F-SDK-9400 (test first): the browser tile reads a story aloud through the host's own voice port (the person's voice right, the reading voice, the sound output and
    /// the consent card are the voice port's); the audit line names the size and never the words; a page cannot agree for the person; without a voice the sentence is
    /// the old one. To remove: this test, `ServicesTales::with_voice` and the bodies of `read_*`, `sound_output`, `consent` and `allow_server` it gives.
    mod reading {
        use super::*;
        use iyakki_ui_sdk::tales::{ReadState, Reading, TalesPort};
        use iyakki_ui_sdk::voice::{VoiceChoice, VoicePort};

        #[derive(Default)]
        struct Seen {
            started: Vec<(String, String, f32, usize)>,
            calls: Vec<&'static str>,
        }
        struct Voice {
            seen: Arc<Mutex<Seen>>,
            denied: bool,
            no_voice: bool,
            no_sound: bool,
            consent: bool,
        }
        impl VoicePort for Voice {
            fn allowed(&mut self) -> bool {
                !self.denied
            }
            fn voices(&mut self) -> Vec<VoiceChoice> {
                if self.no_voice { Vec::new() } else { vec![VoiceChoice { id: "v1".into(), label: "Amy".into(), source: "this computer".into(), takes_speed: true }] }
            }
            fn sound_output(&mut self) -> Result<(), String> {
                if self.no_sound { Err("No sound output.".into()) } else { Ok(()) }
            }
            fn consent(&mut self, _v: &str) -> Option<iyakki_ui_sdk::voice::Consent> {
                self.consent.then(|| iyakki_ui_sdk::voice::Consent { server: "tts.example".into(), text: "Text goes to tts.example.".into() })
            }
            fn allow_server(&mut self, _s: &str) -> Result<(), String> {
                Err("not by a page".into())
            }
            fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String> {
                self.seen.lock().unwrap().started.push((voice.into(), text.into(), speed, from));
                Ok(3)
            }
            fn read_state(&mut self) -> ReadState {
                ReadState { status: Reading::Playing, chunk: 1, chunks: 3, fraction: 0.33, range: (0, 5), word: None }
            }
            fn read_pause(&mut self) {
                self.seen.lock().unwrap().calls.push("pause");
            }
            fn read_resume(&mut self) {
                self.seen.lock().unwrap().calls.push("resume");
            }
            fn read_stop(&mut self) {
                self.seen.lock().unwrap().calls.push("stop");
            }
        }

        fn port(tag: &str, v: Voice) -> (ServicesTales, Arc<Mutex<Vec<String>>>) {
            let dir = crate::testdir::unique("iyakki-tales-read", tag);
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let lines = Arc::new(Mutex::new(Vec::<String>::new()));
            let l2 = lines.clone();
            let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
            (ServicesTales::new(store, policy, audit, || 1).with_voice(Box::new(v)), lines)
        }
        fn voice(seen: &Arc<Mutex<Seen>>) -> Voice {
            Voice { seen: seen.clone(), denied: false, no_voice: false, no_sound: false, consent: false }
        }

        #[test]
        fn a_story_is_read_with_the_first_voice_the_state_follows_and_the_audit_names_the_size_only() {
            let seen = Arc::new(Mutex::new(Seen::default()));
            let (mut p, lines) = port("ok", voice(&seen));
            assert!(p.sound_output().is_ok() && p.consent().is_none());
            assert_eq!(p.read_start("The secret fox.", 2).unwrap(), 3);
            assert_eq!(seen.lock().unwrap().started, vec![("v1".to_string(), "The secret fox.".to_string(), 1.0, 2)]);
            assert_eq!(p.read_state().status, Reading::Playing);
            p.read_pause();
            p.read_resume();
            p.read_stop();
            assert_eq!(seen.lock().unwrap().calls, ["pause", "resume", "stop"]);
            let said = lines.lock().unwrap().join("|");
            assert!(said.contains("story.read 15 characters") && !said.contains("secret"), "{said}");
        }

        #[test]
        fn no_right_no_voice_no_sound_and_a_server_not_agreed_to_are_said_in_words_and_nothing_is_read() {
            let seen = Arc::new(Mutex::new(Seen::default()));
            let mut v = voice(&seen);
            v.denied = true;
            let (mut a, _) = port("denied", v);
            assert!(a.read_start("Hi.", 0).unwrap_err().contains("voice"));
            let mut v = voice(&seen);
            v.no_voice = true;
            let (mut b, _) = port("novoice", v);
            assert!(b.read_start("Hi.", 0).unwrap_err().contains("No reading voice"));
            let mut v = voice(&seen);
            v.no_sound = true;
            let (mut c, _) = port("nosound", v);
            assert_eq!(c.sound_output().unwrap_err(), "No sound output.");
            let mut v = voice(&seen);
            v.consent = true;
            let (mut d, _) = port("consent", v);
            assert_eq!(d.consent().map(|c| c.server), Some("tts.example".into()));
            assert!(d.read_start("Hi.", 0).unwrap_err().contains("tts.example"));
            assert!(d.allow_server("tts.example").unwrap_err().contains("at the computer"));
            assert!(seen.lock().unwrap().started.is_empty(), "nothing was read");
        }
    }

    /// F-SDK-9400 (test first): the browser tile draws the pictures of a saved story with the built-in cartoon composer, asked through the writing model (the same model and the
    /// same card as writing), one picture a scene, redraws one at a time, keeps them in the person's story folder, and audits the count and never the words of the story.
    /// A model whose answer cannot be drawn gives the sketch from the words, so a picture is always made. To remove: this test and the two `pictures_*` bodies.
    mod drawing {
        use super::*;
        use iyakki_ui_sdk::tales::{parse_story, StoryOptions, TalesPort};

        /// A model that answers every request with a plain sentence: no scene, no drawing, so the built-in sketch from the words is what is made.
        struct Plain;
        impl iyakki_shared::chat::ChatBackend for Plain {
            fn complete(&self, _h: &[iyakki_shared::chat::Message]) -> Result<String, String> {
                Ok("I cannot draw that.".into())
            }
        }
        struct Kit;
        impl iyakki_agent_api::SpeechKit for Kit {
            fn revise_target(&self, _c: &iyakki_shared::revise::Context) -> iyakki_shared::dictfix::Target {
                iyakki_shared::dictfix::Target::Ready(crate::settings::ModelChoice { provider: "local".into(), model: "m".into() })
            }
        }
        fn port(tag: &str) -> (ServicesTales, Arc<Mutex<Vec<String>>>) {
            let dir = crate::testdir::unique("iyakki-tales-draw", tag);
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let lines = Arc::new(Mutex::new(Vec::<String>::new()));
            let l2 = lines.clone();
            let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
            (ServicesTales::new(store, policy, audit, || 1).with_writer(Arc::new(Plain), Arc::new(Kit)), lines)
        }
        const LONG: &str = "# The Fox\n\n## At the river\n\nA small fox ran to the river.\n\n## In the wood\n\nA green bird sang in a tall tree.\n";

        #[test]
        fn the_pictures_of_a_saved_story_are_drawn_one_a_scene_redrawn_one_at_a_time_and_audited_by_count() {
            let (mut p, lines) = port("make");
            let e = p.save(&parse_story(LONG, true), &StoryOptions { topic: "a secret fox".into(), ..StoryOptions::default() }).unwrap();
            assert!(p.pictures(&e.id).is_empty());
            let said = p.pictures_make(&e.id).unwrap();
            assert!(said.contains("2 pictures"), "{said}");
            let pics = p.pictures(&e.id);
            assert_eq!(pics.iter().map(|x| x.n).collect::<Vec<_>>(), [1, 2], "one picture a chapter, in order");
            assert!(pics.iter().all(|x| x.model == "built-in"), "{pics:?}");
            let first = p.store.load_pictures(&e.id)[0].bytes.clone();
            assert!(String::from_utf8_lossy(&first).contains("<svg"), "a drawing, not a sentence");
            // making again replaces, it does not pile up; redrawing one keeps the other
            p.pictures_make(&e.id).unwrap();
            assert_eq!(p.pictures(&e.id).len(), 2);
            let second = p.store.load_pictures(&e.id)[1].bytes.clone();
            p.picture_redraw(&e.id, 1).unwrap();
            assert_eq!(p.store.load_pictures(&e.id)[1].bytes, second, "the other picture is as it was");
            assert!(p.picture_redraw(&e.id, 9).unwrap_err().contains("no picture"), "no such picture is said in words");
            assert!(p.pictures_make("no-such-story").is_err());
            let said = lines.lock().unwrap().join("|");
            assert!(said.contains(&format!("story.pictures {} 2", e.id)) && said.contains("story.picture.redraw") && !said.contains("secret") && !said.contains("river"), "{said}");
        }

        /// F-SDK-9994 (test first): the page gets the pixels of a kept picture, decoded here (the page holds no decoder), within the SDK's image limit and no larger than 480 by 270;
        /// a picture that is not there, bytes that cannot be read and a person the policy does not allow give none, and nothing is audited (it is a read of the person's own folder).
        #[test]
        fn the_pixels_of_a_kept_picture_are_decoded_for_the_page_and_a_missing_or_unreadable_one_gives_none() {
            let (mut p, lines) = port("pixels");
            let e = p.save(&parse_story(LONG, true), &StoryOptions { topic: "a fox".into(), ..StoryOptions::default() }).unwrap();
            assert!(p.picture_image(&e.id, 1).is_none(), "nothing drawn yet");
            p.pictures_make(&e.id).unwrap();
            let img = p.picture_image(&e.id, 2).expect("the pixels of picture 2");
            assert!(img.check().is_ok() && img.width <= 480 && img.height <= 270, "{}x{}", img.width, img.height);
            assert!(img.data.chunks(4).any(|px| px[3] > 0), "something is drawn");
            assert!(p.picture_image(&e.id, 0).is_none() && p.picture_image(&e.id, 3).is_none() && p.picture_image("no-such-story", 1).is_none());
            // bytes that are not a picture
            let mut pics = p.store.load_pictures(&e.id);
            pics[0].bytes = b"not a picture at all".to_vec();
            p.store.save_pictures(&e.id, &pics).unwrap();
            assert!(p.picture_image(&e.id, 1).is_none());
            assert!(p.picture_image(&e.id, 2).is_some(), "the other one is still read");
            assert!(!lines.lock().unwrap().iter().any(|l| l.contains("picture_image")), "a read of the person's own folder writes no line");
            // the person's policy does not allow TALES: none
            let dir = crate::testdir::unique("iyakki-tales-draw", "pixels-denied");
            let mut policy = iyakki_sec::policy::Role::Guest.template();
            policy.apps.remove(&iyakki_sec::policy::App::Tales);
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let mut n = ServicesTales::new(store, policy, Arc::new(|_, _| {}), || 1);
            assert!(n.picture_image("x", 1).is_none());
        }

        /// F-SDK-9994 (whole wire, real host, 2026-12-20): the page's end (`CoreTales`) and the host's end (`serve` over the REAL `ServicesTales` with a real
        /// story folder, the real cartoon drawing and the real picture decoder) are joined by the wire's text only. The pixels that come out are the
        /// pixels of the kept picture, within 480 by 270 and the SDK limit; a picture that is not there and a person the policy does not allow give none.
        /// Only the browser that would draw them is not here. To remove: delete this test.
        #[test]
        fn the_pixels_of_a_real_kept_picture_cross_the_wire_from_the_real_host_to_the_pages_end() {
            use iyakki_sdk_tile::kit::Source;
            use iyakki_sdk_tile::ports::Shared;
            use iyakki_sdk_tile::tales::{serve, CoreTales};
            struct Wire(ServicesTales);
            impl Source for Wire {
                fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
                    assert_eq!(domain, "tales");
                    serve(&mut self.0, method, json)
                }
            }
            let (mut host, _lines) = port("wire");
            let e = host.save(&parse_story(LONG, true), &StoryOptions { topic: "a fox".into(), ..StoryOptions::default() }).unwrap();
            host.pictures_make(&e.id).unwrap();
            let kept = host.picture_image(&e.id, 2).expect("the host decodes picture 2");
            let mut page = CoreTales::new(Shared::new(Wire(host)));
            let got = page.picture_image(&e.id, 2).expect("the pixels of picture 2 reach the page");
            assert_eq!((got.width, got.height, got.seq), (kept.width, kept.height, 2));
            assert!(got.data == kept.data, "the page holds exactly the pixels the host decoded");
            assert!(got.check().is_ok() && got.width <= 480 && got.height <= 270, "{}x{}", got.width, got.height);
            assert!(page.picture_image(&e.id, 9).is_none() && page.picture_image("no-such-story", 1).is_none());
            // a person the policy does not allow gets none over the same wire
            let dir = crate::testdir::unique("iyakki-tales-draw", "wire-denied");
            let mut policy = iyakki_sec::policy::Role::Guest.template();
            policy.apps.remove(&iyakki_sec::policy::App::Tales);
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let mut denied = CoreTales::new(Shared::new(Wire(ServicesTales::new(store, policy, Arc::new(|_, _| {}), || 1))));
            assert!(denied.picture_image("x", 1).is_none());
        }

        /// F-SDK-9400 / F-SDK-9946 (test first): with the machine's picture models given, the browser tile draws with them (the same shared drawing as the shell), says in words which way
        /// each was made, falls back to the cartoon when the model cannot, and the audit line names the count and the way, never the story.
        #[test]
        fn the_pictures_are_drawn_by_the_machines_picture_model_and_by_the_cartoon_when_it_cannot() {
            struct Maker(Mutex<Result<Vec<u8>, String>>);
            impl iyakki_shared::story::modelpic::PictureMaker for Maker {
                fn models(&self) -> Vec<(String, String)> {
                    vec![("local".into(), "sd-small".into())]
                }
                fn make(&self, _m: (&str, &str), _prompt: &str, _size: &str, _p: &iyakki_shared::providers::ImageParams) -> Result<(Vec<u8>, u64), String> {
                    self.0.lock().unwrap().clone().map(|b| (b, 3))
                }
            }
            let mut pm = tiny_skia::Pixmap::new(6, 3).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(10, 100, 200, 255));
            let maker = Arc::new(Maker(Mutex::new(Ok(pm.encode_png().unwrap()))));
            let (p, lines) = port("model");
            let mut p = p.with_picture_models(maker.clone());
            let e = p.save(&parse_story(LONG, true), &StoryOptions { topic: "a secret fox".into(), ..StoryOptions::default() }).unwrap();
            assert_eq!(p.pictures_make(&e.id).unwrap(), "Drew 2 pictures with sd-small.");
            let pics = p.pictures(&e.id);
            assert!(pics.iter().all(|x| x.model == "sd-small"), "{pics:?}");
            assert_eq!(p.store.load_pictures(&e.id)[0].ext, "png");
            assert!(p.picture_image(&e.id, 1).is_some());
            assert_eq!(p.picture_redraw(&e.id, 2).unwrap(), "Picture 2 was drawn again with sd-small.");
            *maker.0.lock().unwrap() = Err("the model is not downloaded".into());
            let said = p.pictures_make(&e.id).unwrap();
            assert!(said.contains("built-in cartoon") && said.contains("not downloaded"), "{said}");
            assert!(p.pictures(&e.id).iter().all(|x| x.model == "built-in"));
            let log = lines.lock().unwrap().join("|");
            assert!(log.contains(&format!("story.pictures {} 2 image", e.id)) && log.contains(&format!("story.pictures {} 2 cartoon", e.id)) && !log.contains("secret") && !log.contains("river"), "{log}");
        }

        #[test]
        fn pictures_need_the_writing_model_and_are_refused_in_words_without_it() {
            let dir = crate::testdir::unique("iyakki-tales-draw", "none");
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let mut n = ServicesTales::new(store, policy, Arc::new(|_, _| {}), || 1);
            let e = n.save(&parse_story(LONG, true), &StoryOptions::default()).unwrap();
            assert!(n.pictures_make(&e.id).unwrap_err().contains("TALES app on the computer"));
            assert!(n.picture_redraw(&e.id, 1).unwrap_err().contains("TALES app on the computer"));
            assert!(n.pictures(&e.id).is_empty());
        }
    }

    /// F-SDK-9400 (lane S3, test first): the browser tile writes a story with the machine's writing model. The domain reads the options the tile sent, writes with a model
    /// that is ready (on this computer or one the person agreed to), streams the story as it grows, ends with the story, can be stopped, audits the start by its options and
    /// the LENGTH of the topic (never the topic), and says in words when there is no model or when the model is on a machine the person has not agreed to. Reading aloud and
    /// pictures are still said to be done at the computer. To remove: this test, `ServicesTales::with_writer` and the five methods it gives a real `write_*`.
    mod writing {
        use super::*;
        use iyakki_agent_api::SpeechKit;
        use iyakki_shared::chat::{ChatBackend, Message};
        use iyakki_shared::dictfix::Target;
        use iyakki_ui_sdk::tales::{StoryOptions, TalesPort, Writing};

        struct Writer(Mutex<Vec<String>>);
        impl ChatBackend for Writer {
            fn complete(&self, h: &[Message]) -> Result<String, String> {
                self.0.lock().unwrap().push(h.iter().map(|m| m.content.clone()).collect::<Vec<_>>().join("\n"));
                // F-SDK-9400: a request to change the story is answered with the shorter text
                if h.iter().any(|m| m.content.contains("make it shorter")) {
                    return Ok("# The Fox\n\nA fox ran.\n".into());
                }
                Ok("# The Fox\n\nA fox ran home.\n\nIt was late.\n".into())
            }
        }
        /// A model that always fails, for a revision that must change nothing.
        struct Broken;
        impl ChatBackend for Broken {
            fn complete(&self, _h: &[Message]) -> Result<String, String> {
                Err("the model is away".into())
            }
        }
        struct Kit(Target);
        impl SpeechKit for Kit {
            fn revise_target(&self, _c: &iyakki_shared::revise::Context) -> Target {
                self.0.clone()
            }
        }
        fn ready() -> Target {
            Target::Ready(crate::settings::ModelChoice { provider: "local".into(), model: "m".into() })
        }
        fn port(tag: &str, target: Target) -> (ServicesTales, Arc<Writer>, Arc<Mutex<Vec<String>>>) {
            let dir = crate::testdir::unique("iyakki-tales-write", tag);
            let home = dir.join("home");
            std::fs::create_dir_all(&home).unwrap();
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, home);
            let lines = Arc::new(Mutex::new(Vec::<String>::new()));
            let l2 = lines.clone();
            let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
            let w = Arc::new(Writer(Mutex::new(Vec::new())));
            (ServicesTales::new(store, policy, audit, || 1_792_000_000).with_writer(w.clone(), Arc::new(Kit(target))), w, lines)
        }
        fn opts() -> StoryOptions {
            StoryOptions { topic: "a very private fox".into(), ..StoryOptions::default() }
        }

        #[test]
        fn a_story_is_written_with_the_ready_model_and_the_audit_names_the_options_and_the_length_of_the_topic_only() {
            let (mut p, w, lines) = port("ready", ready());
            assert!(p.write_ready().is_ok());
            p.write_start(&opts()).unwrap();
            let end = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.write_state() {
                Writing::Done(s) => Ok(s),
                Writing::Failed(e) => panic!("{e}"),
                other => Err(format!("{other:?}")),
            });
            assert_eq!(end.title, "The Fox");
            assert!(w.0.lock().unwrap()[0].contains("a very private fox"), "the model was asked about the topic");
            let said = lines.lock().unwrap().join("|");
            assert!(said.contains("story.create") && said.contains("topic 18 chars") && !said.contains("private fox"), "{said}");
            // a second start while the first is over is fine; a stopped run keeps nothing running
            p.write_start(&opts()).unwrap();
            p.write_stop();
            iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || !matches!(p.write_state(), Writing::Working(_)));
            assert!(!matches!(p.write_state(), Writing::Working(_)));
        }

        /// F-SDK-9400 (Test 70, 2026-12-16): the same writing through the person's REAL chat backend of the core (settings, real HTTP client) and a real loopback socket: the topic
        /// leaves in the question of one request to the chosen model, the story that grows is the model's answer, it is kept in the real story store of the folder and the audit
        /// line holds the length of the topic and never the topic.
        #[test]
        fn a_story_is_written_by_the_real_chat_backend_over_a_real_socket_and_kept_in_the_real_store() {
            use crate::providers::{Kind, ProviderCfg};
            let dir = crate::testdir::unique("iyakki-tales-write", "real-socket");
            let home = dir.join("home");
            std::fs::create_dir_all(&home).unwrap();
            let quick: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
            let svc = crate::services::Services::open(&dir.join("svc"), quick.clone(), quick).unwrap();
            let (url, seen) = crate::testfix::loopback_model("# The Fox\n\nA fox ran home.\n\nIt was late.\n");
            {
                let mut st = svc.settings.lock().unwrap();
                let mut p = ProviderCfg::new("local", Kind::Compat);
                p.base_url = Some(url);
                p.models = vec!["m".into()];
                st.upsert_provider(p).unwrap();
                st.set_chat(Some(crate::settings::ModelChoice { provider: "local".into(), model: "m".into() })).unwrap();
            }
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, home);
            let lines = Arc::new(Mutex::new(Vec::<String>::new()));
            let l2 = lines.clone();
            let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
            let mut p = ServicesTales::new(store, policy, audit, || 1_792_000_000).with_writer(svc.chat_backend(), Arc::new(Kit(ready())));
            assert!(p.write_ready().is_ok());
            p.write_start(&opts()).unwrap();
            let end = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.write_state() {
                Writing::Done(s) => Ok(s),
                Writing::Failed(e) => panic!("{e}"),
                other => Err(format!("{other:?}")),
            });
            assert_eq!(end.title, "The Fox");
            {
                let s = seen.lock().unwrap();
                assert_eq!(s.len(), 1, "one request to the model");
                assert!(s[0].0.starts_with("POST /v1/chat/completions") && s[0].1.contains("a very private fox"), "{:?}", s[0]);
            }
            let said = lines.lock().unwrap().join("|");
            assert!(said.contains("story.create") && said.contains("topic 18 chars") && !said.contains("private fox"), "{said}");
            let saved = p.save(&end, &opts()).unwrap();
            let (back, text) = p.open(&saved.id).unwrap();
            assert!(back.title == "The Fox" && text.title == "The Fox", "the story is in the real store of the folder");
            assert!(p.library().iter().any(|e| e.id == saved.id));
        }

        #[test]
        fn no_model_and_a_model_on_a_machine_not_agreed_to_are_said_in_words_and_nothing_is_sent() {
            let (mut p, w, _) = port("nomodel", Target::NoModel);
            assert!(p.write_ready().unwrap_err().contains("No chat model"));
            assert!(p.write_start(&opts()).is_err());
            let (mut q, w2, lines) = port("consent", Target::NeedsConsent(crate::settings::ModelChoice { provider: "cloud".into(), model: "m".into() }, "cloud".into(), "Send the topic to cloud?".into()));
            let e = q.write_ready().unwrap_err();
            assert!(e.contains("another machine") && e.contains("agree"), "{e}");
            assert!(q.write_start(&opts()).is_err());
            assert!(w.0.lock().unwrap().is_empty() && w2.0.lock().unwrap().is_empty(), "nothing was sent to a model");
            assert!(!lines.lock().unwrap().join("|").contains("story.create"), "no run, no start line");
        }

        #[test]
        fn a_port_with_no_writer_still_says_the_story_is_written_at_the_computer_and_reading_and_pictures_are_too() {
            let dir = crate::testdir::unique("iyakki-tales-write", "none");
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let mut p = ServicesTales::new(store, policy, Arc::new(|_, _| {}), || 1);
            assert!(p.write_ready().unwrap_err().contains("TALES app on the computer"));
            assert!(p.read_start("x", 0).unwrap_err().contains("TALES app on the computer"));
            assert!(p.pictures_make("a").unwrap_err().contains("TALES app on the computer"));
        }

        /// F-SDK-9400 (test first, red then green): a saved story is changed by a request. The old text stays as a version, the request is what replaced it, going back is a
        /// version too, the audit line names the story and never the request, and a model that fails or a story that is not there changes nothing and says so.
        #[test]
        fn a_saved_story_is_revised_by_a_request_the_old_text_stays_as_a_version_and_going_back_is_a_version_too() {
            use iyakki_ui_sdk::tales::parse_story;
            let (mut p, _w, lines) = port("revise", ready());
            let e = p.save(&parse_story("# The Fox\n\nA fox ran home.\n\nIt was late.\n", true), &opts()).unwrap();
            assert_eq!(p.versions(&e.id).iter().map(|v| (v.n, v.request.as_str())).collect::<Vec<_>>(), [(1, "")], "a saved story starts with its first text");
            p.revise(&e.id, "make it shorter").unwrap();
            let st = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.write_state() {
                Writing::Done(s) => Ok(s),
                Writing::Failed(e) => panic!("{e}"),
                other => Err(format!("{other:?}")),
            });
            let v = p.versions(&e.id);
            assert_eq!(v.iter().map(|x| (x.n, x.request.as_str())).collect::<Vec<_>>(), [(1, "make it shorter"), (2, "")]);
            assert!(v[0].words > v[1].words, "{v:?}");
            assert_eq!(p.open(&e.id).unwrap().1.words(), st.words(), "the story in the library is the new text");
            let _ = p.write_state();
            assert_eq!(p.versions(&e.id).len(), 2, "asking again does not keep it twice");
            let back = p.restore(&e.id, 1).unwrap();
            assert_eq!(back.words(), v[0].words);
            let v = p.versions(&e.id);
            assert_eq!((v.len(), v[1].request.as_str()), (3, "Go back to version 1"), "going back is a version too");
            assert!(p.restore(&e.id, 9).is_err());
            let said = lines.lock().unwrap().join("|");
            assert!(said.contains(&format!("story.revise {}", e.id)) && said.contains("story.version") && !said.contains("shorter"), "{said}");
        }

        #[test]
        fn a_revision_that_cannot_run_changes_nothing_and_says_so() {
            use iyakki_ui_sdk::tales::parse_story;
            let (mut p, w, _) = port("revise-no", ready());
            assert!(p.revise("no-such-story", "make it shorter").is_err());
            let e = p.save(&parse_story("# The Fox\n\nA fox ran home.\n", true), &opts()).unwrap();
            assert!(p.revise(&e.id, "  ").unwrap_err().contains("Say what to change"));
            assert!(w.0.lock().unwrap().is_empty(), "nothing was sent to the model");
            // a model that fails: the story is as it was, no new version
            let (mut q, _, _) = port("revise-broken", ready());
            q.writer = Some((Arc::new(Broken), Arc::new(Kit(ready()))));
            let e = q.save(&parse_story("# The Fox\n\nA fox ran home.\n", true), &opts()).unwrap();
            q.revise(&e.id, "make it shorter").unwrap();
            let why = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match q.write_state() {
                Writing::Failed(e) => Ok(e),
                other => Err(format!("{other:?}")),
            });
            assert!(why.contains("not changed"), "{why}");
            assert_eq!(q.versions(&e.id).len(), 1);
            // no model on this port at all
            let dir = crate::testdir::unique("iyakki-tales-write", "revise-none");
            let policy = iyakki_sec::policy::Role::Admin.template();
            let store = crate::storykit::open_at(&policy, "amy", &dir, dir.join("home"));
            let mut n = ServicesTales::new(store, policy, Arc::new(|_, _| {}), || 1);
            let e = n.save(&parse_story("# The Fox\n\nA fox ran home.\n", true), &opts()).unwrap();
            assert!(n.revise(&e.id, "make it shorter").unwrap_err().contains("TALES app on the computer"));
        }

        #[test]
        fn the_calls_that_send_text_to_a_model_or_a_voice_ask_the_person_first_and_the_others_do_not() {
            for m in ["write_start", "revise", "read_start", "pictures_make", "picture_redraw"] {
                assert!(crate::webservice::tiledomain::card_for("tales", m).is_some(), "{m} asks");
            }
            for m in ["library", "open", "write_state", "write_stop", "read_state", "save", "delete"] {
                assert!(crate::webservice::tiledomain::card_for("tales", m).is_none(), "{m} does not ask");
            }
            assert!(crate::webservice::tiledomain::card_for("flows", "write_start").is_none(), "only the domains named ask");
            let words = crate::webservice::tiledomain::card_for("tales", "write_start").unwrap();
            assert!(words.contains("writing model") && !words.contains('{'), "{words}");
        }
    }
}
