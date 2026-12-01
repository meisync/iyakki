//! TALES (WRITE AND LISTEN) on the UI SDK, the shell's side: the app's `TalesPort` over the same services the usual TALES screen uses (`story_port.rs`: the person's story
//! library, the PDF writer, the chat model the person chose in Settings, the audit log) and over the reading voice of the VOICE app's port (`voice_sdk.rs`: the voice desk,
//! the consent card, the story reader, the sound output check). The app is the crate `iyakki-app-tales`; the tile that carries it is `sdk_apps::TalesTile`, the person's
//! choice under the id `tales` (`display_sdk_apps_set` with app `tales`); the usual screen (`story.rs` over `iyakki-tile-tales`) stays the default and has the pictures,
//! the chat that revises a story, saved sound and the external coding agents.
//!
//! The model gets no tools: one request in, the story streams out on a thread of its own and the app takes what has come at every heartbeat.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_story_kit::{parse_story, ModelPlan, Story, StoryEntry, StoryOptions};
use iyakki_tile_tales::port::TalesPort as Old;
use iyakki_ui_sdk::tales::{Consent, ReadState, TalesPort, Writing};
use iyakki_ui_sdk::voice::VoicePort;

use super::voice_sdk::CoreVoicePort;
use super::AppCx;

/// What the writing thread shares with the port.
#[derive(Default)]
struct Run {
    raw: Mutex<String>,
    /// The thread is done: the whole text, or why not.
    done: Mutex<Option<Result<String, String>>>,
    stop: AtomicBool,
}

pub struct CoreTalesPort {
    cx: AppCx,
    voice: CoreVoicePort,
    run: Option<Arc<Run>>,
}

impl CoreTalesPort {
    pub fn new(cx: &AppCx) -> CoreTalesPort {
        CoreTalesPort { cx: cx.clone(), voice: CoreVoicePort::new(cx), run: None }
    }

    /// The model that writes: the one the person chose in Settings, else the chat's.
    fn backend(&self) -> Arc<dyn iyakki_chat_model::ChatBackend> {
        let cx = &self.cx;
        match iyakki_story_kit::plan_model(Old::chat_choice(cx).as_ref(), &Old::text_models(cx), "model") {
            ModelPlan::Chosen(c) => Old::chat_backend_for(cx, c),
            ModelPlan::SameAsChat { .. } => Old::chat(cx),
        }
    }

    /// The reading voice: the first one that can be used now.
    fn voice_id(&mut self) -> Result<String, String> {
        self.voice.voices().into_iter().next().map(|v| v.id).ok_or_else(|| "No reading voice is set up yet.".to_string())
    }
}

impl Drop for CoreTalesPort {
    fn drop(&mut self) {
        // the app is closed: what is written and what is read stops
        if let Some(r) = &self.run {
            r.stop.store(true, Ordering::SeqCst);
        }
        self.voice.read_stop();
    }
}

/// The options of a saved story as its entry kept them (the pictures are off in this slice).
fn options_of(e: &StoryEntry) -> StoryOptions {
    use iyakki_story_kit::{Audience, Genre, Length, PictureMode, Tone};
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

impl TalesPort for CoreTalesPort {
    /// The suggestions the usual screen shows under the idea: the same parser (`iyakki_story_kit::parse_hints`).
    fn hints(&mut self, idea: &str) -> Vec<iyakki_ui_sdk::tales::Hint> {
        use iyakki_ui_sdk::tales::Hint;
        let h = iyakki_story_kit::parse_hints(idea);
        let mut v = Vec::new();
        if let Some((l, said)) = h.length {
            v.push(Hint { kind: "Length".into(), value: l.label().into(), said });
        }
        if let Some((l, said)) = h.language {
            v.push(Hint { kind: "Language".into(), value: l, said });
        }
        if let Some((g, said)) = h.genre {
            v.push(Hint { kind: "Kind".into(), value: g.label().into(), said });
        }
        if let Some((t, said)) = h.tone {
            v.push(Hint { kind: "Tone".into(), value: t.label().into(), said });
        }
        v
    }

    fn allowed(&mut self) -> bool {
        let ok = self.cx.session.policy.allows_app(iyakki_sec::policy::App::Tales);
        if !ok {
            Old::audit(&self.cx, "tales.denied", "use");
        }
        ok
    }

    fn library(&mut self) -> Vec<StoryEntry> {
        Old::story_store(&self.cx).list()
    }

    fn open(&mut self, id: &str) -> Result<(StoryEntry, Story), String> {
        Old::story_store(&self.cx).load(id).map(|d| (d.entry, d.story))
    }

    fn set_favourite(&mut self, id: &str, on: bool) -> Result<(), String> {
        Old::story_store(&self.cx).set_favourite(id, on)
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        Old::story_store(&self.cx).delete(id)?;
        Old::audit(&self.cx, "story.delete", id);
        Ok(())
    }

    fn save(&mut self, story: &Story, opts: &StoryOptions) -> Result<StoryEntry, String> {
        let e = Old::story_store(&self.cx).save(story, opts, Old::clock(&self.cx)())?;
        Old::audit(&self.cx, "story.save", &e.id);
        Ok(e)
    }

    fn pdf(&mut self, id: &str) -> Result<String, String> {
        let store = Old::story_store(&self.cx);
        let doc = store.load(id)?;
        let now = Old::clock(&self.cx)() as i64;
        let made = Old::story_pdf(&self.cx, &doc.story, &options_of(&doc.entry), &store.load_pictures(id), now)?;
        let (_, replaced) = store.save_pdf(id, &made.bytes)?;
        Old::audit(&self.cx, "story.pdf", id);
        Ok(format!("Saved Stories/{id}/story.pdf ({} page{}){}.", made.pages, if made.pages == 1 { "" } else { "s" }, if replaced { "; the earlier copy was replaced" } else { "" }))
    }

    fn write_ready(&mut self) -> Result<(), String> {
        if Old::text_models(&self.cx).is_empty() && Old::chat_choice(&self.cx).is_none() {
            return Err("No writing model is set up: add one in Settings -> Models.".into());
        }
        Ok(())
    }

    fn write_start(&mut self, opts: &StoryOptions) -> Result<(), String> {
        if let Some(r) = &self.run {
            r.stop.store(true, Ordering::SeqCst);
        }
        let msgs = iyakki_story_kit::messages(opts)?;
        let chat = self.backend();
        Old::audit(&self.cx, "story.create", &format!("{} {} {} {} pictures off topic {} chars", opts.audience.id(), opts.genre.id(), opts.length.id(), opts.language, opts.topic.chars().count()));
        let run = Arc::new(Run::default());
        let r = run.clone();
        crate::tab::spawn(move || {
            // no tools are ever passed: the model can only write
            let out = chat
                .complete_tools_stream(&msgs, &[], &mut |piece| {
                    if !piece.is_empty() {
                        r.raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_str(piece);
                    }
                    !r.stop.load(Ordering::SeqCst)
                })
                .map(|t| t.text);
            *r.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(out);
        });
        self.run = Some(run);
        Ok(())
    }

    fn write_state(&mut self) -> Writing {
        let Some(run) = &self.run else { return Writing::Idle };
        let mut raw = run.raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let done = run.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let stopped = run.stop.load(Ordering::SeqCst);
        match done {
            None if stopped => {
                let st = parse_story(&raw, true);
                if st.blocks.is_empty() { Writing::Idle } else { Writing::Done(st) }
            }
            None => Writing::Working(parse_story(&raw, false)),
            Some(r) => {
                match &r {
                    Ok(full) if !full.trim().is_empty() => raw = full.clone(),
                    _ => {}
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
            r.stop.store(true, Ordering::SeqCst);
        }
    }

    fn sound_output(&mut self) -> Result<(), String> {
        self.voice.sound_output()
    }

    fn consent(&mut self) -> Option<Consent> {
        let id = self.voice_id().ok()?;
        self.voice.consent(&id)
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        self.voice.allow_server(server)
    }

    fn read_start(&mut self, text: &str, from: usize) -> Result<usize, String> {
        let id = self.voice_id()?;
        self.voice.read_start(text, &id, 1.0, from)
    }

    fn read_state(&mut self) -> ReadState {
        self.voice.read_state()
    }

    fn read_pause(&mut self) {
        self.voice.read_pause();
    }

    fn read_resume(&mut self) {
        self.voice.read_resume();
    }

    fn read_stop(&mut self) {
        self.voice.read_stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::TalesTile;
    use crate::apps::App;
    use iyakki_ui_sdk::tales::Reading;

    #[test]
    fn the_port_reads_the_persons_library_refuses_what_is_not_there_in_words_and_reads_nothing_until_asked() {
        let cx = crate::apps::tests::cx_with_admin_store("tales-sdk-port");
        let mut p = CoreTalesPort::new(&cx);
        assert!(p.library().is_empty(), "a fresh account has no stories");
        assert!(p.open("nope").is_err() && p.delete("nope").is_err() && p.set_favourite("nope", true).is_err());
        assert!(p.pdf("nope").is_err());
        assert!(p.save(&Story::default(), &StoryOptions::default()).is_err(), "an empty story is not kept");
        assert_eq!(p.read_state().status, Reading::Idle, "nothing starts by itself");
        assert_eq!(p.write_state(), Writing::Idle);
        p.read_stop();
    }

    #[test]
    fn a_saved_story_is_listed_opened_made_a_favourite_and_deleted_through_the_persons_store() {
        let cx = crate::apps::tests::cx_with_admin_store("tales-sdk-store");
        let mut p = CoreTalesPort::new(&cx);
        let story = parse_story("# The Moon Boat\n\nA boy found a boat made of moonlight.\n\nHe sailed away.", true);
        let e = p.save(&story, &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        let list = p.library();
        assert_eq!((list.len(), list[0].id.as_str()), (1, e.id.as_str()));
        let (entry, text) = p.open(&e.id).unwrap();
        assert_eq!((entry.id.as_str(), text.blocks.is_empty()), (e.id.as_str(), false));
        p.set_favourite(&e.id, true).unwrap();
        assert!(p.library()[0].favourite);
        p.delete(&e.id).unwrap();
        assert!(p.library().is_empty());
    }

    #[test]
    fn the_port_reads_the_hints_of_an_idea_with_the_parser_of_the_usual_screen_and_offers_nothing_it_cannot_do() {
        let cx = crate::apps::tests::cx_with_admin_store("tales-sdk-hints");
        let mut p = CoreTalesPort::new(&cx);
        let h = p.hints("A long bedtime story in Tamil about a fox");
        let kinds: Vec<&str> = h.iter().map(|x| x.kind.as_str()).collect();
        assert!(kinds.contains(&"Length") && kinds.contains(&"Language") && kinds.contains(&"Kind"), "{h:?}");
        assert_eq!(h.iter().find(|x| x.kind == "Language").unwrap().value, "Tamil");
        assert!(p.hints("a fox").is_empty());
        assert!(p.models().is_empty(), "the model choice, versions, pictures and saved sound are the usual screen's until the port has them");
        assert_eq!(p.revise("x", "y").unwrap_err(), iyakki_ui_sdk::tales::NO_REVISE);
    }

    #[test]
    fn the_tile_opens_the_tales_app_and_names_it_like_the_usual_screen() {
        let t = TalesTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Tales", false));
    }
}
