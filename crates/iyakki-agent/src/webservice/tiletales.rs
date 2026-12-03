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
}

/// One story being written on a thread of its own: what has arrived so far, how it ended, and the person's stop.
#[derive(Default)]
struct WriteRun {
    raw: Mutex<String>,
    done: Mutex<Option<Result<String, String>>>,
    stop: std::sync::atomic::AtomicBool,
}

impl ServicesTales {
    pub fn new(store: iyakki_shared::story::StoryStore, policy: iyakki_sec::policy::Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, now: fn() -> u64) -> ServicesTales {
        ServicesTales { store, policy, audit, now, writer: None, run: None }
    }

    /// F-SDK-9400: the same port able to write a story with this model. The topic is sent only to a model the speech kit says is on this computer or one the person agreed
    /// to (a model on another machine is agreed to once in the TALES app on the computer); the browser asks the person on a card before each start (`card_for`). Reading
    /// aloud and pictures stay at the computer. To remove: this method, the `writer` and `run` fields and the five `write_*` bodies (the trait's refusals come back).
    pub fn with_writer(mut self, chat: Arc<dyn crate::chat::ChatBackend>, kit: Arc<dyn iyakki_agent_api::SpeechKit>) -> ServicesTales {
        self.writer = Some((chat, kit));
        self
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
        if let Some(r) = &self.run {
            r.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let run = Arc::new(WriteRun::default());
        let r = run.clone();
        std::thread::Builder::new()
            .name("iyakki-story".into())
            .spawn(move || {
                // no tools are ever passed: the model can only write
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
    fn write_state(&mut self) -> iyakki_ui_sdk::tales::Writing {
        use iyakki_ui_sdk::tales::{parse_story, Writing};
        let Some(run) = self.run.clone() else { return Writing::Idle };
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
    fn write_stop(&mut self) {
        if let Some(r) = &self.run {
            r.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    fn pictures_make(&mut self, _id: &str) -> Result<String, String> {
        Err(TALES_AT_THE_COMPUTER.into())
    }
    fn picture_redraw(&mut self, _id: &str, _n: usize) -> Result<String, String> {
        Err(TALES_AT_THE_COMPUTER.into())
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
    fn sound_output(&mut self) -> Result<(), String> {
        Err(TALES_AT_THE_COMPUTER.into())
    }
    fn consent(&mut self) -> Option<iyakki_ui_sdk::tales::Consent> {
        None
    }
    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        Err(TALES_AT_THE_COMPUTER.into())
    }
    fn read_start(&mut self, _text: &str, _from: usize) -> Result<usize, String> {
        Err(TALES_AT_THE_COMPUTER.into())
    }
    fn read_state(&mut self) -> iyakki_ui_sdk::tales::ReadState {
        iyakki_ui_sdk::tales::ReadState::idle()
    }
    fn read_pause(&mut self) {}
    fn read_resume(&mut self) {}
    fn read_stop(&mut self) {}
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
                Ok("# The Fox\n\nA fox ran home.\n\nIt was late.\n".into())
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
