//! TALES (WRITE AND LISTEN) on the UI SDK, the shell's side: the app's `TalesPort` over the same services the usual TALES screen uses (`story_port.rs`: the person's story
//! library, the PDF writer, the chat model the person chose in Settings, the audit log) and over the reading voice of the VOICE app's port (`voice_sdk.rs`: the voice desk,
//! the consent card, the story reader, the sound output check). The app is the crate `iyakki-app-tales`; the tile that carries it is `sdk_apps::TalesTile`, the person's
//! choice under the id `tales` (`display_sdk_apps_set` with app `tales`); the usual screen (`story.rs` over `iyakki-tile-tales`) stays the default and has the pictures,
//! the chat that revises a story, saved sound and the external coding agents.
//!
//! The model gets no tools: one request in, the story streams out on a thread of its own and the app takes what has come at every heartbeat.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_chat_model::{ChatBackend, Message, Role};
use iyakki_story_kit::{parse_story, ModelPlan, Story, StoryChat, StoryEntry, StoryOptions};
use iyakki_story_model::ModelChoice;
use iyakki_tile_tales::port::{AgentRunReq, TalesPort as Old};
use iyakki_ui_sdk::tales::{Consent, Model, Prefs, ReadState, TalesPort, Version, Writing};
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
    /// A revision of a saved story: it is kept as the next version when the run ends, once.
    revise: Mutex<Option<Revise>>,
}

/// What a revision needs to be kept.
struct Revise {
    id: String,
    opts: StoryOptions,
    request: String,
}

/// Who writes: the person's model, or an external coding agent (the person's choice, kept in the story preferences).
enum Writer {
    Own(Arc<dyn ChatBackend>),
    /// The checks that wait on the machine (is the agent installed, the key from the vault, the work folder) run on the writing thread, never on the screen's.
    Agent(String, Box<dyn FnOnce() -> Result<AgentRunReq, String> + Send>),
}

pub struct CoreTalesPort {
    cx: AppCx,
    voice: CoreVoicePort,
    run: Option<Arc<Run>>,
    /// What was done with the pictures of each story in this session, oldest first (F-SDK-3111; kept in memory, the audit log keeps the lasting lines).
    pic_log: Vec<(String, Vec<String>)>,
    /// F-SDK-9970a: the voice the person chose for reading (empty: the first one that can be used now) and its speed. Kept for this window's session; the voices themselves are the core's.
    chosen_voice: String,
    speed: f32,
    /// Tests: the voices the core offers (the real voice desk finds none in a test world).
    #[cfg(test)]
    test_voices: Option<Vec<iyakki_ui_sdk::voice::VoiceChoice>>,
    /// Tests: the picture maker the machine offers (made-up models and pictures).
    #[cfg(test)]
    test_maker: Option<Arc<dyn iyakki_story_kit::modelpic::PictureMaker>>,
    /// Tests: the core's picture backend (the one LAB draws with) and the models the machine offers, made up.
    #[cfg(test)]
    test_backend: Option<(Arc<dyn iyakki_shared::lab::PictureBackend>, Vec<(String, String)>)>,
}

impl CoreTalesPort {
    pub fn new(cx: &AppCx) -> CoreTalesPort {
        // F-SDK-9970b: the choice of the last visit comes back from the person's story preferences (the store checks the account's folders); a speed outside the range is not taken
        let kept = Old::story_store(cx).load_prefs();
        let speed = if (0.5..=2.0).contains(&kept.speed) { kept.speed } else { 1.0 };
        CoreTalesPort {
            cx: cx.clone(),
            voice: CoreVoicePort::new(cx),
            run: None,
            pic_log: Vec::new(),
            chosen_voice: kept.voice.unwrap_or_default(),
            speed,
            #[cfg(test)]
            test_voices: None,
            #[cfg(test)]
            test_maker: None,
            #[cfg(test)]
            test_backend: None,
        }
    }

    /// The voices the core offers now.
    fn offered(&mut self) -> Vec<iyakki_ui_sdk::voice::VoiceChoice> {
        #[cfg(test)]
        if let Some(v) = &self.test_voices {
            return v.clone();
        }
        self.voice.voices()
    }

    /// Keep the choice in the person's story preferences; a store that refuses (an account that may not write there) leaves the choice for this session only.
    fn keep_choice(&self) {
        let store = Old::story_store(&self.cx);
        let mut p = store.load_prefs();
        p.voice = (!self.chosen_voice.is_empty()).then(|| self.chosen_voice.clone());
        p.speed = self.speed;
        let _ = store.save_prefs(&p);
    }

    /// The model that writes: the one chosen on the Tales screen, else the chat's.
    fn backend(&self) -> Arc<dyn ChatBackend> {
        let cx = &self.cx;
        let p = Old::story_store(cx).load_prefs();
        match iyakki_story_kit::plan_model(p.model.as_ref(), &Old::text_models(cx), "model") {
            ModelPlan::Chosen(c) => Old::chat_backend_for(cx, c),
            ModelPlan::SameAsChat { .. } => match self.default_chat().map(|c| c.id) {
                // 2026-12-17: the model the person chose in the Chat app (a free model or a provider's model) writes when Tales has no choice of its own
                Some(id) if p.model.is_none() && id.starts_with(iyakki_ui_sdk::assistant::KEYLESS_PREFIX) => Old::keyless_backend(cx, &id).unwrap_or_else(|| Old::chat(cx)),
                Some(id) if p.model.is_none() && !id.starts_with(super::agent_choices::EXT) && id != "default" => match id.split_once('/') {
                    Some((provider, model)) => Old::chat_backend_for(cx, ModelChoice { provider: provider.into(), model: model.into() }),
                    None => Old::chat(cx),
                },
                _ => Old::chat(cx),
            },
        }
    }

    /// 2026-12-17 (owner, Lenovo): the model the person chose for the Chat app (its own key, `ext/copilot/...`, `provider/model`, `keyless/...`) when the core still
    /// lists it: what Tales writes with when the person made no choice of its own. The same list the Chat chip reads, through the core.
    fn default_chat(&self) -> Option<iyakki_core_api::assistant::Choice> {
        let (core, user) = (&self.cx.core, &self.cx.session.user);
        let kept = core.app_data().get(user, super::sdk_apps::CHAT_APP, super::chat_sdk::MODEL_KEY).filter(|k| !k.is_empty() && k != "default")?;
        core.assistant().models(user).into_iter().find(|c| c.id == kept)
    }

    /// The words of the default row: `Default chat model (GitHub Copilot . Claude Haiku 4.5)`, or the old settings model, or nothing.
    fn default_label(&self) -> String {
        if let Some(c) = self.default_chat() {
            let name = if c.provider.is_empty() || c.name.is_empty() { c.label } else { format!("{} \u{b7} {}", c.provider, c.name) };
            return format!("Default chat model ({name})");
        }
        match Old::chat_choice(&self.cx) {
            Some(c) => format!("Default chat model ({} \u{b7} {})", c.provider, c.model),
            None => "Default chat model".into(),
        }
    }

    /// Who writes this run. A chosen coding agent that cannot be used is said in words (nothing is written by another model behind the person's back).
    fn writer(&self, msgs: &[Message]) -> Result<Writer, String> {
        let cx = &self.cx;
        let p = Old::story_store(cx).load_prefs();
        let mut p = p;
        if p.agent.is_none() && p.model.is_none() {
            // the Chat app's own choice is an agent (GitHub Copilot, Claude Code): it writes, as the same row of the writer chooser would
            if let Some(a) = self.default_chat().and_then(|c| super::agent_choices::of(&[c]).into_iter().next()) {
                p.agent = Some(a.agent);
                p.agent_model = a.model;
            }
        }
        let Some(id) = p.agent.clone() else { return Ok(Writer::Own(self.backend())) };
        let Some(label) = Old::agent_label(cx, &id) else { return Err("The coding agent you chose is not set up any more (Settings -> Agents). Choose another writer.".into()) };
        if !Old::may_run_commands(cx) {
            return Err(format!("{label} is off for your account (it may not run commands). Choose another writer."));
        }
        let (cx, msgs) = (cx.clone(), msgs.to_vec());
        let name = id.clone();
        Ok(Writer::Agent(name, Box::new(move || {
            Old::agent_check(&cx, &id).map_err(|fix| format!("{label} is not ready: {fix}"))?;
            let key_ref = Old::agent_key_ref(&cx, &id);
            let workspace = Old::data_dir(&cx).join("tales-agent");
            std::fs::create_dir_all(&workspace).map_err(|e| format!("{label} has no folder to work in: {e}."))?;
            let (system, prompt) = (msgs.first().map(|m| m.content.clone()).unwrap_or_default(), msgs.get(1).map(|m| m.content.clone()).unwrap_or_default());
            Ok(AgentRunReq { agent: id, workspace, prompt, system, model: p.agent_model.clone(), key_ref, audit: Old::audit_fn(&cx), on_usage: Old::usage_fn(&cx), exe: crate::apps::linuxwin_port::core_program().unwrap_or_default() })
        })))
    }

    /// Run the model or the agent on a thread of its own; `revise` says the result is a new version of a saved story.
    fn start_run(&mut self, msgs: Vec<Message>, writer: Writer, revise: Option<Revise>) {
        if let Some(r) = &self.run {
            r.stop.store(true, Ordering::SeqCst);
        }
        let run = Arc::new(Run { revise: Mutex::new(revise), ..Run::default() });
        let r = run.clone();
        let worker = Old::worker(&self.cx);
        crate::tab::spawn(move || {
            let out = match writer {
                // no tools are ever passed: the model can only write
                Writer::Own(chat) => chat
                    .complete_tools_stream(&msgs, &[], &mut |piece| {
                        if !piece.is_empty() {
                            r.raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_str(piece);
                        }
                        !r.stop.load(Ordering::SeqCst)
                    })
                    .map(|t| t.text),
                // an agent sends the story so far each time it grows
                Writer::Agent(_, make) => match make() {
                    Err(e) => Err(e),
                    Ok(req) => {
                    let h = worker.start_agent(req);
                    iyakki_story_kit::follow_run(h.as_ref(), &|| r.stop.load(Ordering::SeqCst), &mut |t| *r.raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = t.to_string(), &mut |_| {})
                    }
                },
            };
            *r.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(out);
        });
        self.run = Some(run);
    }

    /// One line in the picture log of a story.
    fn log_picture(&mut self, id: &str, line: String) {
        match self.pic_log.iter_mut().find(|(k, _)| k == id) {
            Some((_, v)) => v.push(line),
            None => self.pic_log.push((id.to_string(), vec![line])),
        }
    }

    /// Keep a finished revision as the next version of its story, with the person's request in the conversation kept beside it. The story as kept.
    fn keep_revision(&self, job: &Revise, story: &Story) -> Result<Story, String> {
        let store = Old::story_store(&self.cx);
        let n = store.save_revision(&job.id, story, &job.opts)?;
        let mut chat = store.load_chat(&job.id).unwrap_or_default();
        chat.messages.push(Message::user(job.request.clone()));
        chat.messages.push(Message::assistant(format!("Version {n} is the story now.")));
        chat.version = n;
        store.save_chat(&job.id, &chat)?;
        Old::audit(&self.cx, "story.version", &format!("{} v{n}", job.id));
        store.load(&job.id).map(|d| d.story)
    }

    /// The requests that made each new version, oldest first (what the conversation kept beside the story says).
    fn requests(&self, id: &str) -> Vec<String> {
        let chat: StoryChat = Old::story_store(&self.cx).load_chat(id).unwrap_or_default();
        chat.messages.iter().filter(|m| m.role == Role::User).map(|m| m.content.clone()).collect()
    }

    fn state_of(&self, run: &Run) -> Writing {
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

    /// The reading voice: the one the person chose while it is still offered, else the first one that can be used now.
    /// F-SDK-9946: the picture models the machine offers (`image_models()` through the core), and what asks them. None when the machine has none.
    fn picture_maker(&self) -> Option<(Arc<dyn iyakki_story_kit::modelpic::PictureMaker>, (String, String))> {
        #[cfg(test)]
        if let Some(m) = &self.test_maker {
            let first = m.models().into_iter().next()?;
            return Some((m.clone(), first));
        }
        #[cfg(test)]
        if let Some((b, models)) = &self.test_backend {
            let first = models.first().cloned()?;
            return Some((Arc::new(CxMaker { backend: Some(b.clone()), worker: Old::worker(&self.cx), models: models.clone() }), first));
        }
        let models = Old::image_models(&self.cx);
        let first = models.first().cloned()?;
        let backend = self.cx.services.b5().lab_backends().map(|(p, _)| p);
        Some((Arc::new(CxMaker { backend, worker: Old::worker(&self.cx), models }), first))
    }

    fn voice_id(&mut self) -> Result<String, String> {
        let all = self.offered();
        if !self.chosen_voice.is_empty() {
            if let Some(v) = all.iter().find(|v| v.id == self.chosen_voice) {
                return Ok(v.id.clone());
            }
        }
        all.into_iter().next().map(|v| v.id).ok_or_else(|| "No reading voice is set up yet.".to_string())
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

/// The options of a saved story drawn as the built-in cartoon, and the character sheet derived from its words.
fn cartoon_of(doc: &iyakki_story_kit::StoryDoc) -> (StoryOptions, iyakki_scene::CharacterSheet) {
    let opts = StoryOptions { drawing: iyakki_story_model::DrawingMode::Cartoon, ..options_of(&doc.entry) };
    let sheet = iyakki_scene::CharacterSheet::derive(&opts.topic, &opts.characters, &doc.story.units().join("\n\n"));
    (opts, sheet)
}

/// F-SDK-9946: the picture models of the machine, asked through the same worker the usual screen uses (`generate_image`).
struct CxMaker {
    backend: Option<Arc<dyn iyakki_shared::lab::PictureBackend>>,
    worker: Arc<dyn iyakki_tile_tales::port::TalesWorker>,
    models: Vec<(String, String)>,
}

impl iyakki_story_kit::modelpic::PictureMaker for CxMaker {
    fn models(&self) -> Vec<(String, String)> {
        self.models.clone()
    }
    fn make(&self, model: (&str, &str), prompt: &str, size: &str, params: &iyakki_provider_kind::ImageParams) -> Result<(Vec<u8>, u64), String> {
        // KI-9542: over the UI socket the core serves the picture backend LAB draws with, not `generate_image_traced`; ask that one first
        if let Some(b) = &self.backend {
            let (w, h) = params.size.or_else(|| size.split_once('x').and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)))).unwrap_or((512, 512));
            let seed = params.seed.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64));
            let req = iyakki_shared::lab::PictureRequest { provider: model.0.to_string(), model: model.1.to_string(), prompt: prompt.to_string(), negative: params.negative.clone(), width: w, height: h, steps: params.steps, seed };
            return match b.draw(&req) {
                (Ok((bytes, _)), trace) => Ok((bytes, trace.ms)),
                (Err(e), _) => Err(e),
            };
        }
        match self.worker.generate_image(Some(model), prompt, size, params) {
            (Ok((_, _, bytes, _)), trace) => Ok((bytes, trace.ms)),
            (Err(e), _) => Err(e),
        }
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
        let (path, replaced) = store.save_pdf(id, &made.bytes)?;
        Old::audit(&self.cx, "story.pdf", id);
        // KI-36202: the real, absolute path (the chat's PDF tools accept it as it is); the path relative to the Tales root was "not found, or not allowed" for them
        Ok(format!("Saved {} ({} page{}){}.", path.display(), made.pages, if made.pages == 1 { "" } else { "s" }, if replaced { "; the earlier copy was replaced" } else { "" }))
    }

    fn write_ready(&mut self) -> Result<(), String> {
        // a coding agent the person picked and that is set up writes without a chat model
        let agent_picked = Old::story_store(&self.cx).load_prefs().agent.is_some_and(|a| Old::agent_known(&self.cx, &a));
        if !agent_picked && Old::text_models(&self.cx).is_empty() && Old::chat_choice(&self.cx).is_none() && self.default_chat().is_none() {
            return Err(iyakki_ui_sdk::tales::NO_MODEL_YET.into());
        }
        Ok(())
    }

    fn write_start(&mut self, opts: &StoryOptions) -> Result<(), String> {
        let msgs = iyakki_story_kit::messages(opts)?;
        let writer = self.writer(&msgs)?;
        let who = match &writer {
            Writer::Own(_) => "model".to_string(),
            Writer::Agent(name, _) => format!("agent {name}"),
        };
        Old::audit(&self.cx, "story.create", &format!("{} {} {} {} pictures off topic {} chars {who}", opts.audience.id(), opts.genre.id(), opts.length.id(), opts.language, opts.topic.chars().count()));
        self.start_run(msgs, writer, None);
        Ok(())
    }

    fn write_state(&mut self) -> Writing {
        let Some(run) = self.run.clone() else { return Writing::Idle };
        let w = self.state_of(&run);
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

    fn write_stop(&mut self) {
        if let Some(r) = &self.run {
            r.stop.store(true, Ordering::SeqCst);
        }
    }

    /// The writers the person may choose: the chat's model, every enabled model and every coding agent that is set up (an agent runs outside the system).
    fn models(&mut self) -> Vec<Model> {
        let cx = &self.cx;
        let mut v = vec![Model { id: String::new(), label: self.default_label(), agent: false }];
        for (provider, model) in Old::text_models(cx) {
            v.push(Model { id: format!("model:{provider}/{model}"), label: format!("{model} \u{b7} {provider}"), agent: false });
        }
        for e in Old::agent_entries(cx) {
            v.push(Model { id: format!("agent:{}", e.id), label: if e.ready { e.label } else { format!("{} (not ready)", e.label) }, agent: true });
        }
        // 2026-12-16: the agents and models the chat chip offers (`Claude Code · Sonnet`), read from the same list of the core: one row for each, after the agent's own
        let entries: Vec<String> = Old::agent_entries(cx).into_iter().map(|e| e.id).collect();
        for a in super::agent_choices::offered(cx.core.assistant(), &cx.session.user) {
            if !a.model.is_empty() && entries.contains(&a.agent) {
                v.push(Model { id: format!("agent:{}/{}", a.agent, a.model), label: a.label, agent: true });
            }
        }
        v
    }

    fn model(&mut self) -> String {
        let p = Old::story_store(&self.cx).load_prefs();
        if let Some(a) = p.agent.filter(|a| Old::agent_known(&self.cx, a)) {
            let with_model = format!("agent:{a}/{}", p.agent_model);
            if !p.agent_model.is_empty() && self.models().iter().any(|m| m.id == with_model) {
                return with_model;
            }
            return format!("agent:{a}");
        }
        match p.model {
            Some(c) => format!("model:{}/{}", c.provider, c.model),
            None => String::new(),
        }
    }

    fn set_model(&mut self, id: &str) -> Result<(), String> {
        let list = self.models();
        let Some(m) = list.iter().find(|m| m.id == id) else { return Err("That writer is not in the list: choose one from Models.".into()) };
        let store = Old::story_store(&self.cx);
        let mut p = store.load_prefs();
        if id.is_empty() {
            p.model = None;
            p.agent = None;
        } else if let Some(a) = id.strip_prefix("agent:") {
            // `agent:<agent>/<model>`: the agent and the model the person chose; `agent:<agent>`: the agent's own choice of model
            let (agent, model) = a.split_once('/').unwrap_or((a, ""));
            p.agent = Some(agent.to_string());
            p.agent_model = model.to_string();
        } else {
            let pair = Old::text_models(&self.cx).into_iter().find(|(pr, mo)| format!("model:{pr}/{mo}") == id);
            let Some((provider, model)) = pair else { return Err("That model is not set up any more.".into()) };
            p.model = Some(ModelChoice { provider, model });
            p.agent = None;
        }
        store.save_prefs(&p)?;
        Old::audit(&self.cx, "story.model", &m.label);
        Ok(())
    }

    /// The pictures kept with a saved story, in the order they are shown on the page (F-SDK-7450). Making and redrawing them with a picture model is a
    /// real run and is its own row; the built-in composer's and the model's pictures are listed alike, by what made them. To remove: delete this method.
    fn pictures(&mut self, id: &str) -> Vec<iyakki_ui_sdk::tales::PictureInfo> {
        Old::story_store(&self.cx)
            .load_pictures(id)
            .into_iter()
            .enumerate()
            .map(|(i, p)| iyakki_ui_sdk::tales::PictureInfo {
                n: i + 1,
                caption: if p.title.is_empty() { p.scene_text.clone() } else { p.title.clone() },
                state: "drawn".into(),
                model: if p.model.is_empty() { "built-in".into() } else { p.model.clone() },
            })
            .collect()
    }

    /// Draw the pictures of a saved story, one a scene (F-SDK-7450, F-SDK-9946): with the picture model the machine offers (`image_models()`, the first one) when there is one, else
    /// with the built-in cartoon composer; a scene the picture model cannot draw is drawn by the cartoon and the sentence says so. The writing model (the one that writes) composes
    /// each scene; the story text goes only there, the picture model gets the prompt of one scene. The pictures are kept in the person's story folder as the usual screen keeps them.
    /// To remove: this method and `picture_redraw` (the trait's refusals come back).
    fn pictures_make(&mut self, id: &str) -> Result<String, String> {
        let store = Old::story_store(&self.cx);
        let doc = store.load(id)?;
        let (opts, sheet) = cartoon_of(&doc);
        let scenes = iyakki_story_model::scenes(&doc.story, 8);
        if scenes.is_empty() {
            return Err("This story has no paragraphs to draw yet.".into());
        }
        let chat = self.backend();
        let maker = self.picture_maker();
        let pair = maker.as_ref().map(|(m, name)| (name, &**m as &dyn iyakki_story_kit::modelpic::PictureMaker));
        let mut pics = Vec::new();
        let (mut by_model, mut failed) = (0usize, None::<String>);
        for sc in &scenes {
            let (pic, why) = iyakki_story_kit::modelpic::draw_one(&*chat, &doc.story, &opts, &sheet, sc, pair)?;
            by_model += usize::from(pic.mode == "image");
            failed = failed.or(why);
            pics.push(pic);
        }
        store.save_pictures(id, &pics)?;
        // the story by name, the count and the way, never its words
        Old::audit(&self.cx, "story.pictures", &format!("{id} {} {}", pics.len(), iyakki_story_kit::modelpic::way_of(pics.len(), by_model)));
        let said = iyakki_story_kit::modelpic::said_after_drawing(pics.len(), by_model, maker.as_ref().map(|(_, n)| n.1.as_str()), failed.as_deref());
        self.log_picture(id, said.clone());
        Ok(said)
    }

    /// What was done with the pictures of this story in this session.
    fn picture_log(&mut self, id: &str) -> Vec<String> {
        self.pic_log.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// Draw picture `n` again; the others are kept as they were (with the picture model when there is one, as `pictures_make`).
    fn picture_redraw(&mut self, id: &str, n: usize) -> Result<String, String> {
        let store = Old::story_store(&self.cx);
        let doc = store.load(id)?;
        let mut pics = store.load_pictures(id);
        if n == 0 || n > pics.len() {
            return Err(format!("There is no picture {n} in this story."));
        }
        let (opts, sheet) = cartoon_of(&doc);
        let scenes = iyakki_story_model::scenes(&doc.story, 8);
        let sc = scenes.iter().find(|s| s.text == pics[n - 1].scene_text).or_else(|| scenes.get(n - 1)).ok_or("This picture's scene is not in the story any more.")?;
        let chat = self.backend();
        let maker = self.picture_maker();
        let pair = maker.as_ref().map(|(m, name)| (name, &**m as &dyn iyakki_story_kit::modelpic::PictureMaker));
        let (pic, why) = iyakki_story_kit::modelpic::draw_one(&*chat, &doc.story, &opts, &sheet, sc, pair)?;
        let said = iyakki_story_kit::modelpic::said_after_redraw(n, maker.as_ref().map(|(_, n)| n.1.as_str()), why.as_deref());
        pics[n - 1] = pic;
        store.save_pictures(id, &pics)?;
        Old::audit(&self.cx, "story.picture.redraw", &format!("{id} {n}"));
        // the log keeps its older words when the cartoon alone drew it
        self.log_picture(id, if maker.is_some() { said.clone() } else { format!("Drew picture {n} again.") });
        Ok(said)
    }

    /// The picture itself as pixels (F-SDK-3111): the kept bytes (a cartoon is SVG, a model's picture PNG or JPEG) decoded by the leaf decoder to straight RGBA no larger than
    /// 480 by 270, so it is under the SDK's image limit and the page needs no decoder. Bytes it cannot read, a picture that is not there and a story it does not know
    /// give none, and the page shows the caption line only. To remove: delete this method (the trait's default gives none).
    fn picture_image(&mut self, id: &str, n: usize) -> Option<iyakki_ui_sdk::canvas::Image> {
        let pics = Old::story_store(&self.cx).load_pictures(id);
        let p = pics.get(n.checked_sub(1)?)?;
        let flat = iyakki_picdecode::lesson::flat_within(&p.bytes, 480.0, 270).ok()?;
        let img = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: flat.width, height: flat.height, seq: n as u64, data: Arc::new(flat.rgba) };
        img.check().ok()?;
        Some(img)
    }

    fn prefs(&mut self) -> Prefs {
        let p = Old::story_store(&self.cx).load_prefs();
        Prefs { autosave: p.auto_save, read_when_written: p.read_while_writing }
    }

    fn set_prefs(&mut self, want: &Prefs) -> Result<(), String> {
        let store = Old::story_store(&self.cx);
        let mut p = store.load_prefs();
        p.auto_save = want.autosave;
        p.read_while_writing = want.read_when_written;
        store.save_prefs(&p)?;
        Old::audit(&self.cx, "story.prefs", &format!("autosave {} read {}", want.autosave, want.read_when_written));
        Ok(())
    }

    /// Change a saved story as asked: the model (or the coding agent) gets the story as data with the earlier requests and writes it again; the result is kept as
    /// the next version when it is over.
    fn revise(&mut self, id: &str, request: &str) -> Result<(), String> {
        if self.run.as_ref().is_some_and(|r| r.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_none()) {
            return Err("A story is being written now: wait until it is done, or stop it first.".into());
        }
        let store = Old::story_store(&self.cx);
        let doc = store.load(id)?;
        let mut opts = options_of(&doc.entry);
        // what the request says about the length, the language, the kind or the tone counts like the choices of the screen
        let h = iyakki_story_kit::parse_revision_hints(request);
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
        let msgs = iyakki_story_kit::revision_messages(&opts, &doc.story, &self.requests(id), request)?;
        let writer = self.writer(&msgs)?;
        Old::audit(&self.cx, "story.revise", id);
        self.start_run(msgs, writer, Some(Revise { id: id.to_string(), opts, request: request.trim().to_string() }));
        Ok(())
    }

    /// The kept texts, oldest first; the request of each is what replaced it.
    fn versions(&mut self, id: &str) -> Vec<Version> {
        let store = Old::story_store(&self.cx);
        let requests = self.requests(id);
        (1..=store.versions(id)).map(|n| Version { n: n as usize, request: requests.get(n as usize - 1).cloned().unwrap_or_default(), words: store.load_version(id, n).map(|d| d.story.words()).unwrap_or(0) }).collect()
    }

    /// Go back to version `n`: its text is kept as the newest version, so going back can be undone.
    fn restore(&mut self, id: &str, n: usize) -> Result<Story, String> {
        let store = Old::story_store(&self.cx);
        let doc = store.load_version(id, n as u32)?;
        let opts = options_of(&doc.entry);
        let job = Revise { id: id.to_string(), opts, request: format!("Go back to version {n}") };
        self.keep_revision(&job, &doc.story)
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
        self.voice.read_start(text, &id, self.speed, from)
    }

    fn read_state(&mut self) -> ReadState {
        self.voice.read_state()
    }

    // F-SDK-9970a: the reading voices are the core's (the voice desk's own list: this computer's voices and the servers the person agreed to); the choice and the speed are kept for the session
    // and used by the next reading. The sound level is the story reader's own (F-SDK-9970c, `read_level` below).
    fn read_voices(&mut self) -> Vec<iyakki_ui_sdk::voice::VoiceChoice> {
        self.offered()
    }

    fn read_voice(&mut self) -> String {
        self.voice_id().unwrap_or_default()
    }

    fn set_read_voice(&mut self, id: &str) -> Result<(), String> {
        if !self.offered().iter().any(|v| v.id == id) {
            return Err("That voice is not offered here: choose one from the list.".into());
        }
        self.chosen_voice = id.to_string();
        self.keep_choice();
        Ok(())
    }

    fn read_speed(&mut self) -> f32 {
        self.speed
    }

    /// F-SDK-9970c: the level bars follow the reader that plays the story.
    fn read_level(&mut self) -> f32 {
        self.voice.read_level()
    }

    fn set_read_speed(&mut self, speed: f32) -> Result<(), String> {
        if self.offered().is_empty() {
            return Err(iyakki_ui_sdk::tales::NO_VOICES.into());
        }
        if !(0.5..=2.0).contains(&speed) {
            return Err("The reading speed is between 0.5 and 2.".into());
        }
        self.speed = speed;
        self.keep_choice();
        Ok(())
    }

    /// F-SDK-7450: play the sound saved with the story, piece by piece, through the same story reader and speaker as a reading (so `read_state`, pause, resume and
    /// stop work as they do for a reading). The pieces are the usual screen's own (`load_audio_pieces`); a story with no saved sound, or a sound with no index, says
    /// so in words and nothing starts. To remove: delete this method (the trait's default then refuses).
    fn audio_play(&mut self, id: &str) -> Result<(), String> {
        let store = Old::story_store(&self.cx);
        // a story that is not there has no saved sound either: the same sentence (the older port test says so)
        let doc = store.load(id).map_err(|_| iyakki_ui_sdk::tales::NO_AUDIO.to_string())?;
        if !doc.entry.has_audio {
            return Err(iyakki_ui_sdk::tales::NO_AUDIO.into());
        }
        let pieces = store.load_audio_pieces(id)?;
        let chunks: Vec<iyakki_story_model::Chunk> = pieces.iter().map(|p| p.0.clone()).collect();
        self.voice.play_saved(chunks, Arc::new(iyakki_story_kit::PrebuiltSynth::new(&pieces)))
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

    /// KI-36202 (test first): the saved PDF is reported by its real, absolute path, which the chat's PDF tools accept (a path relative to the Tales root was refused by them as
    /// "not found, or not allowed"), and the note names the real folder.
    #[test]
    fn the_pdf_of_a_story_is_reported_by_its_absolute_path_that_exists_and_names_the_real_folder() {
        let mut p = port_with("tales-sdk-pdf-path", &[]);
        let e = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        let said = p.pdf(&e.id).unwrap();
        let path = said.strip_prefix("Saved ").and_then(|r| r.split(" (").next()).unwrap_or("").to_string();
        let path = std::path::Path::new(&path);
        assert!(path.is_absolute() && path.is_file() && path.ends_with(format!("{}/story.pdf", e.id)), "{said}");
        assert!(!said.contains("Downloads"), "{said}");
        let again = p.pdf(&e.id).unwrap();
        assert!(again.contains("the earlier copy was replaced") && again.contains(&*path.to_string_lossy()), "{again}");
    }

    #[test]
    fn the_port_reads_the_persons_library_refuses_what_is_not_there_in_words_and_reads_nothing_until_asked() {
        let mut p = port_with("tales-sdk-port", &[]);
        assert!(p.library().is_empty(), "a fresh account has no stories");
        assert!(p.open("nope").is_err() && p.delete("nope").is_err() && p.set_favourite("nope", true).is_err());
        assert!(p.pdf("nope").is_err());
        assert!(p.save(&Story::default(), &StoryOptions::default()).is_err(), "an empty story is not kept");
        assert_eq!(p.read_state().status, Reading::Idle, "nothing starts by itself");
        assert_eq!(p.write_state(), Writing::Idle);
        p.read_stop();
    }

    /// F-SDK-9970a (test first): the shell port offers the core's reading voices, remembers the person's choice and speed for the next reading, and refuses a voice that is not offered and a speed
    /// outside the range, in words, changing nothing.
    #[test]
    fn the_port_offers_the_cores_reading_voices_keeps_the_choice_and_speed_and_refuses_what_is_not_offered() {
        let cx = crate::apps::tests::cx_with_admin_store("tales-sdk-voices");
        let mut p = CoreTalesPort::new(&cx);
        let offered: Vec<String> = crate::apps::voice_sdk::CoreVoicePort::new(&cx).voices().into_iter().map(|v| v.id).collect();
        assert_eq!(p.read_voices().into_iter().map(|v| v.id).collect::<Vec<_>>(), offered, "the core's own list");
        assert_eq!(p.read_voice(), offered.first().cloned().unwrap_or_default(), "no choice yet: the first usable voice");
        assert!(p.set_read_voice("no-such-voice").is_err());
        assert_eq!(p.read_voice(), offered.first().cloned().unwrap_or_default(), "a refused choice changes nothing");
        for id in &offered {
            p.set_read_voice(id).unwrap();
            assert_eq!(&p.read_voice(), id);
            assert_eq!(&p.voice_id().unwrap(), id, "the next reading uses the chosen voice");
        }
        assert_eq!(p.read_speed(), 1.0);
        if offered.is_empty() {
            assert_eq!(p.set_read_speed(1.5).unwrap_err(), iyakki_ui_sdk::tales::NO_VOICES);
        } else {
            p.set_read_speed(1.5).unwrap();
            assert_eq!(p.read_speed(), 1.5);
            for bad in [0.1, 5.0, f32::NAN] {
                assert!(p.set_read_speed(bad).is_err(), "{bad}");
            }
            assert_eq!(p.read_speed(), 1.5, "a refused speed changes nothing");
        }
        assert_eq!(p.read_level(), 0.0, "nothing is read: no level");
    }

    /// F-SDK-9970b (test first): the chosen voice and speed are kept in the person's own story preferences (the store the usual screen uses, checked against the account's folders), so a new
    /// port, as after a restart, starts with them; a voice that is not offered any more is not used (the first usable one is), a refused choice is not kept, and the level stays 0.
    #[test]
    fn the_chosen_voice_and_speed_are_kept_for_the_next_start_and_a_voice_that_went_away_is_not_used() {
        let cx = crate::apps::tests::cx_with_admin_store("tales-sdk-keep");
        let choices = || -> Vec<iyakki_ui_sdk::voice::VoiceChoice> { ["alpha", "beta"].iter().map(|id| iyakki_ui_sdk::voice::VoiceChoice { id: id.to_string(), label: id.to_string(), takes_speed: true, source: String::new() }).collect() };
        let offered: Vec<String> = choices().into_iter().map(|v| v.id).collect();
        let mut p = CoreTalesPort::new(&cx);
        p.test_voices = Some(choices());
        assert_eq!(p.read_speed(), 1.0, "nothing kept yet");
        let last = offered.last().unwrap().clone();
        p.set_read_voice(&last).unwrap();
        p.set_read_speed(1.5).unwrap();
        assert!(p.set_read_speed(9.0).is_err());
        drop(p);
        let mut q = CoreTalesPort::new(&cx);
        q.test_voices = Some(choices());
        assert_eq!(q.read_voice(), last, "the voice is back after a restart");
        assert_eq!(q.read_speed(), 1.5, "and so is the speed");
        // a voice the core does not offer any more is not used
        let store = Old::story_store(&cx);
        let mut prefs = store.load_prefs();
        prefs.voice = Some("gone-voice".into());
        store.save_prefs(&prefs).unwrap();
        let mut r = CoreTalesPort::new(&cx);
        r.test_voices = Some(choices());
        assert_eq!(r.read_voice(), offered[0], "the first usable voice instead");
        assert_eq!(r.read_speed(), 1.5);
        assert_eq!(r.read_level(), 0.0, "nothing is played: the bars stay off");
    }

    #[test]
    fn a_saved_story_is_listed_opened_made_a_favourite_and_deleted_through_the_persons_store() {
        let mut p = port_with("tales-sdk-store", &[]);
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
        assert!(p.pictures("x").is_empty(), "the pictures and the saved sound are the usual screen's until the port has them");
        assert!(p.pictures_make("x").is_err(), "a story it does not know gets no pictures");
        assert_eq!(p.audio_play("x").unwrap_err(), iyakki_ui_sdk::tales::NO_AUDIO);
    }

    // F-SDK-7450: the pictures kept with a saved story are listed by the shell port (making and redrawing them with a picture model is the next
    // row, a real run). To remove: delete this test and `pictures` in the port (it then keeps the trait's empty default).
    #[test]
    fn the_port_lists_the_pictures_kept_with_a_saved_story_in_order_with_what_made_each_and_a_story_with_none_lists_none() {
        use iyakki_story_model::StoredPic;
        let mut p = port_with("tales-sdk-pics", &[]);
        let story = parse_story("# The Moon Boat\n\nA boy found a boat made of moonlight.\n\nHe sailed away.", true);
        let e = p.save(&story, &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert!(p.pictures(&e.id).is_empty(), "a story with no pictures lists none");
        let pic = |unit: usize, title: &str, source: &str, provider: &str, model: &str| StoredPic {
            scene_text: format!("scene {unit}"),
            unit,
            title: title.into(),
            prompt: String::new(),
            style: String::new(),
            mode: String::new(),
            ext: "svg".into(),
            bytes: b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
            source: source.into(),
            size: String::new(),
            variants: Vec::new(),
            look: String::new(),
            seed: None,
            provider: provider.into(),
            model: model.into(),
            ms: 0,
        };
        Old::story_store(&p.cx).save_pictures(&e.id, &[pic(1, "The boat", "built-in cartoon", "", ""), pic(2, "The sail", "picture model", "local", "sd-small")]).unwrap();
        let list = p.pictures(&e.id);
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!((list[0].n, list[0].caption.as_str(), list[0].state.as_str(), list[0].model.as_str()), (1, "The boat", "drawn", "built-in"));
        assert_eq!((list[1].n, list[1].caption.as_str(), list[1].state.as_str(), list[1].model.as_str()), (2, "The sail", "drawn", "sd-small"));
        assert!(p.pictures("not-a-story").is_empty(), "an id it does not know lists none");
    }

    // F-SDK-7450 (test first): the shell port draws the pictures of a saved story with the built-in cartoon composer, asked through the writing model of the person (the
    // same one that writes), one picture a scene, kept in the person's story folder; redrawing one keeps the others; a model whose answers cannot be drawn gives the
    // sketch from the words. The picture models of the machine (real image backends) are a real run and stay a separate part. To remove: this test and the two
    // `pictures_*` bodies of the port (the trait's refusals come back).
    #[test]
    fn the_port_draws_the_pictures_of_a_saved_story_with_the_built_in_cartoon_and_redraws_one() {
        let mut p = port_with("tales-sdk-draw", &["No.", "No.", "No.", "No.", "No.", "No.", "No.", "No."]);
        let e = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert!(p.pictures(&e.id).is_empty());
        assert_eq!(p.pictures_make(&e.id).unwrap(), "Drew 1 picture.");
        let list = p.pictures(&e.id);
        assert_eq!((list.len(), list[0].model.as_str()), (1, "built-in"), "{list:?}");
        let kept = Old::story_store(&p.cx).load_pictures(&e.id);
        assert!(String::from_utf8_lossy(&kept[0].bytes).contains("<svg"), "a drawing, not a sentence");
        assert!(p.picture_image(&e.id, 1).is_some(), "the drawing decodes to pixels");
        assert_eq!(p.picture_redraw(&e.id, 1).unwrap(), "Picture 1 was drawn again.");
        assert_eq!(p.pictures(&e.id).len(), 1, "a redraw does not add one");
        assert!(p.picture_redraw(&e.id, 5).unwrap_err().contains("no picture 5"));
        // F-SDK-3111: the log of the pictures says what was done, oldest first, and only for this story
        assert_eq!(p.picture_log(&e.id), ["Drew 1 picture.", "Drew picture 1 again."]);
        assert!(p.picture_log("not-a-story").is_empty());
        assert!(p.picture_redraw("not-a-story", 1).is_err());
    }

    /// A picture maker with made-up models: what it answers can be changed, and every ask is kept (model, prompt, size).
    struct FakeMaker {
        models: Mutex<Vec<(String, String)>>,
        out: Mutex<Result<Vec<u8>, String>>,
        asked: Mutex<Vec<(String, String, String)>>,
    }
    impl iyakki_story_kit::modelpic::PictureMaker for FakeMaker {
        fn models(&self) -> Vec<(String, String)> {
            self.models.lock().unwrap().clone()
        }
        fn make(&self, model: (&str, &str), prompt: &str, size: &str, _p: &iyakki_provider_kind::ImageParams) -> Result<(Vec<u8>, u64), String> {
            self.asked.lock().unwrap().push((format!("{}/{}", model.0, model.1), prompt.to_string(), size.to_string()));
            self.out.lock().unwrap().clone().map(|b| (b, 0))
        }
    }

    // F-SDK-9946 (test first): with a picture model set up on the machine (`image_models()`), the pictures of a saved story are drawn by it, one a scene, kept as the usual screen keeps
    // them (png, the model's name, the prompt, the size); the story text goes to the writing model and the scene's brief to the picture model only; when the picture model cannot,
    // the built-in cartoon draws it and the sentence says so; with no picture model the cartoon draws as before. Fakes only: no real picture model was run.
    #[test]
    fn the_pictures_of_a_story_are_drawn_by_the_machines_picture_model_when_there_is_one_and_by_the_cartoon_when_it_fails_or_there_is_none() {
        let mut p = port_with("tales-sdk-imgmodel", &["A calm bay at dusk, soft light.", "A boy on a small glowing boat, moonlight.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No."]);
        let e = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        let mut pm = tiny_skia::Pixmap::new(8, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(30, 90, 200, 255));
        let maker = Arc::new(FakeMaker { models: Mutex::new(vec![("local".into(), "sd-small".into())]), out: Mutex::new(Ok(pm.encode_png().unwrap())), asked: Mutex::default() });
        p.test_maker = Some(maker.clone());
        assert_eq!(p.pictures_make(&e.id).unwrap(), "Drew 1 picture with sd-small.");
        let kept = Old::story_store(&p.cx).load_pictures(&e.id);
        assert_eq!((kept.len(), kept[0].ext.as_str(), kept[0].mode.as_str(), kept[0].model.as_str(), kept[0].provider.as_str()), (1, "png", "image", "sd-small", "local"), "{kept:?}");
        assert!(!kept[0].prompt.is_empty() && kept[0].size == "8x4", "{kept:?}");
        let list = p.pictures(&e.id);
        assert_eq!((list.len(), list[0].model.as_str(), list[0].state.as_str()), (1, "sd-small", "drawn"), "{list:?}");
        assert!(p.picture_image(&e.id, 1).is_some(), "the model's picture decodes to pixels");
        {
            let got = maker.asked.lock().unwrap();
            assert_eq!(got.len(), 1, "one request a scene");
            assert_eq!(got[0].0, "local/sd-small");
            assert!(!got[0].1.contains("He sailed away."), "the brief, not the whole story: {}", got[0].1);
        }
        assert_eq!(p.picture_log(&e.id), ["Drew 1 picture with sd-small."]);
        assert!(p.cx.audit.recent(100).iter().any(|l| l.contains("story.pictures") && l.contains(" 1 image")), "the audit line names the count and the way, not the words");
        assert_eq!(p.picture_redraw(&e.id, 1).unwrap(), "Picture 1 was drawn again with sd-small.");
        assert_eq!(maker.asked.lock().unwrap().len(), 2);
        // the picture model fails: the cartoon draws it and the sentence says why
        *maker.out.lock().unwrap() = Err("the model is not downloaded".to_string());
        let said = p.pictures_make(&e.id).unwrap();
        assert!(said.starts_with("Drew 1 picture") && said.contains("built-in cartoon") && said.contains("not downloaded"), "{said}");
        assert_eq!(Old::story_store(&p.cx).load_pictures(&e.id)[0].mode, "cartoon");
        // a picture model that sends back bytes that are not a picture is refused the same way
        *maker.out.lock().unwrap() = Ok(b"not a picture".to_vec());
        assert!(p.pictures_make(&e.id).unwrap().contains("built-in cartoon"));
        // no picture model: the cartoon, as before
        maker.models.lock().unwrap().clear();
        assert_eq!(p.pictures_make(&e.id).unwrap(), "Drew 1 picture.");
    }

    /// The core's picture backend (the one LAB draws with, served over the UI socket) made up: every request is kept, the answer can be changed.
    struct FakeBackend {
        out: Mutex<Result<Vec<u8>, String>>,
        asked: Mutex<Vec<iyakki_shared::lab::PictureRequest>>,
    }
    impl iyakki_shared::lab::PictureBackend for FakeBackend {
        fn draw(&self, r: &iyakki_shared::lab::PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_provider_kind::ImageTrace) {
            self.asked.lock().unwrap().push(r.clone());
            (self.out.lock().unwrap().clone().map(|b| (b, "png")), iyakki_provider_kind::ImageTrace { ms: 7, ..Default::default() })
        }
    }

    // KI-9542 (test first): the UI socket does not serve `generate_image_traced`, so TALES must ask the picture model through the core's picture backend, the object LAB draws
    // with (`lab_backends()`), and use the answer; the built-in cartoon draws only when the backend fails or the machine offers no picture model. Fakes only.
    #[test]
    fn make_pictures_asks_the_picture_model_through_the_core_picture_backend_and_falls_back_to_the_cartoon_only_when_it_fails_or_none_exists() {
        let mut p = port_with("tales-sdk-backend", &["A calm bay at dusk.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No."]);
        let e = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        let mut pm = tiny_skia::Pixmap::new(8, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(30, 90, 200, 255));
        let backend = Arc::new(FakeBackend { out: Mutex::new(Ok(pm.encode_png().unwrap())), asked: Mutex::default() });
        p.test_backend = Some((backend.clone(), vec![("lab-lemonade".into(), "SD-Turbo".into())]));
        assert_eq!(p.pictures_make(&e.id).unwrap(), "Drew 1 picture with SD-Turbo.");
        let kept = Old::story_store(&p.cx).load_pictures(&e.id);
        assert_eq!((kept[0].mode.as_str(), kept[0].model.as_str(), kept[0].provider.as_str()), ("image", "SD-Turbo", "lab-lemonade"), "{kept:?}");
        {
            let got = backend.asked.lock().unwrap();
            assert_eq!(got.len(), 1, "one request a scene");
            assert_eq!((got[0].provider.as_str(), got[0].model.as_str()), ("lab-lemonade", "SD-Turbo"));
            assert!(got[0].width > 0 && got[0].height > 0 && !got[0].prompt.contains("He sailed away."), "{:?}", got[0]);
        }
        assert!(p.cx.audit.recent(100).iter().any(|l| l.contains("story.pictures") && l.contains(" 1 image")));
        // the backend fails: the cartoon draws it and the sentence says why
        *backend.out.lock().unwrap() = Err("the model server did not answer".to_string());
        let said = p.pictures_make(&e.id).unwrap();
        assert!(said.contains("built-in cartoon") && said.contains("did not answer"), "{said}");
        // no picture model on the machine: the cartoon, as before
        p.test_backend = Some((backend.clone(), Vec::new()));
        assert_eq!(p.pictures_make(&e.id).unwrap(), "Drew 1 picture.");
    }

    // F-SDK-3111: the shell port hands the picture over as pixels, decoded by the leaf decoder (iyakki-picdecode), within the SDK's image limit; bytes it cannot
    // read, a picture that is not there and a story it does not know give none. To remove: delete this test and `picture_image` of the port.
    #[test]
    fn the_port_decodes_a_kept_picture_to_pixels_and_gives_none_for_bytes_it_cannot_read_or_a_picture_that_is_not_there() {
        use iyakki_story_model::StoredPic;
        let mut p = port_with("tales-sdk-picimg", &[]);
        let story = parse_story("# The Moon Boat\n\nA boy found a boat made of moonlight.\n\nHe sailed away.", true);
        let e = p.save(&story, &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        let pic = |unit: usize, bytes: &[u8]| StoredPic {
            scene_text: format!("scene {unit}"),
            unit,
            title: format!("Picture {unit}"),
            prompt: String::new(),
            style: String::new(),
            mode: String::new(),
            ext: "svg".into(),
            bytes: bytes.to_vec(),
            source: "built-in cartoon".into(),
            size: String::new(),
            variants: Vec::new(),
            look: String::new(),
            seed: None,
            provider: String::new(),
            model: String::new(),
            ms: 0,
        };
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='320' height='200'><rect width='320' height='200' fill='#3366cc'/></svg>";
        Old::story_store(&p.cx).save_pictures(&e.id, &[pic(1, svg), pic(2, b"this is not a picture")]).unwrap();
        let img = p.picture_image(&e.id, 1).expect("the cartoon is decoded");
        assert_eq!(img.format, iyakki_ui_sdk::canvas::ImageFormat::Rgba);
        assert!(img.width > 0 && img.height > 0 && img.check().is_ok(), "{}x{} within the SDK's limits", img.width, img.height);
        assert_eq!(img.data.len(), img.width as usize * img.height as usize * 4);
        assert!(img.width <= 480 && img.height <= 270, "{}x{}: no larger than the page draws", img.width, img.height);
        assert!(p.picture_image(&e.id, 2).is_none(), "bytes that are no picture give none");
        assert!(p.picture_image(&e.id, 3).is_none() && p.picture_image(&e.id, 0).is_none(), "a picture that is not there gives none");
        assert!(p.picture_image("not-a-story", 1).is_none());
    }

    // F-SDK-7450: the sound saved with a story plays through the story reader, as the usual screen plays it, and is read through `read_state` like a reading.
    // A story with no saved sound says so in words and starts nothing. To remove: delete this test and `audio_play` of the port.
    #[test]
    fn the_sound_saved_with_a_story_is_played_through_the_reader_and_a_story_without_sound_or_an_unknown_one_says_so_in_words() {
        use iyakki_story_model::Chunk;
        let mut p = port_with("tales-sdk-audio", &[]);
        let story = parse_story(STORY, true);
        let e = p.save(&story, &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert_eq!(p.audio_play(&e.id).unwrap_err(), iyakki_ui_sdk::tales::NO_AUDIO, "nothing saved yet");
        assert_eq!(p.read_state().status, iyakki_ui_sdk::voice::Reading::Idle, "and nothing started");
        assert!(p.audio_play("not-a-story").is_err());
        // two pieces of silence (a 44-byte wav header each is enough for the reader) saved with their index
        let chunks: Vec<Chunk> = story.units().iter().enumerate().map(|(i, t)| Chunk { unit: i, start: 0, end: t.chars().count(), text: t.clone() }).collect();
        let wav = {
            let mut w = b"RIFF".to_vec();
            w.extend_from_slice(&36u32.to_le_bytes());
            w.extend_from_slice(b"WAVEfmt ");
            w.extend_from_slice(&[16, 0, 0, 0, 1, 0, 1, 0, 0x40, 0x1f, 0, 0, 0x80, 0x3e, 0, 0, 2, 0, 16, 0]);
            w.extend_from_slice(b"data");
            w.extend_from_slice(&0u32.to_le_bytes());
            w
        };
        let starts: Vec<f32> = (0..chunks.len()).map(|i| i as f32).collect();
        Old::story_store(&p.cx).save_audio_indexed(&e.id, &wav, &chunks, &starts).unwrap();
        p.audio_play(&e.id).unwrap();
        let s = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
            let s = p.read_state();
            if s.status == iyakki_ui_sdk::voice::Reading::Idle { Err("not started".to_string()) } else { Ok(s) }
        });
        assert!(s.chunks >= 1, "the reader was handed the saved pieces: {s:?}");
        p.read_stop();
    }

    // F-SDK-9970c (test first): the level bars follow the reader that plays the story: the port gives what the reader says (cut to 0..1), 0 when nothing plays, and asks the reader at most every 50 ms.
    #[test]
    fn the_level_of_the_port_is_the_readers_level_cut_to_zero_to_one_and_asked_at_most_every_fifty_milliseconds() {
        use iyakki_story_model::{Snapshot, Status, StoryReader};
        use std::sync::atomic::{AtomicU32, Ordering};
        struct Loud(AtomicU32, std::sync::atomic::AtomicUsize);
        impl StoryReader for Loud {
            fn level(&self) -> f32 {
                self.1.fetch_add(1, Ordering::SeqCst);
                f32::from_bits(self.0.load(Ordering::SeqCst))
            }
            fn status(&self) -> Status {
                Status::Playing
            }
            fn snapshot(&self) -> Snapshot {
                Snapshot { status: Status::Playing, chunk: 0, unit: 0, range: (0, 0), chunks: 1, fraction: 0.0, ready: 1, word: None, word_exact: false, timing: Default::default() }
            }
        }
        let cx = crate::apps::tests::cx_with_admin_store("tales-sdk-level");
        let mut v = CoreVoicePort::new(&cx);
        let loud = Arc::new(Loud(AtomicU32::new(0.6f32.to_bits()), Default::default()));
        v.set_reader_for_test(loud.clone());
        assert_eq!(v.read_level(), 0.6);
        assert_eq!(v.read_level(), 0.6);
        assert_eq!(loud.1.load(Ordering::SeqCst), 1, "the reader is asked once in the same moment");
        for (given, want) in [(7.0f32, 1.0f32), (-2.0, 0.0), (f32::NAN, 0.0)] {
            v.expire_level_for_test();
            loud.0.store(given.to_bits(), Ordering::SeqCst);
            assert_eq!(v.read_level(), want, "{given}");
        }
        // the port of the app gives the same, and a port that plays nothing gives 0
        let mut p = port_with("tales-sdk-level-port", &[]);
        assert_eq!(p.read_level(), 0.0);
        p.voice.set_reader_for_test(loud.clone());
        p.voice.expire_level_for_test();
        loud.0.store(0.25f32.to_bits(), Ordering::SeqCst);
        assert_eq!(p.read_level(), 0.25);
    }

    /// A model that writes what the test scripted, a piece at a time.
    struct Scripted(Mutex<Vec<String>>);

    impl iyakki_chat_model::ChatBackend for Scripted {
        fn complete(&self, _h: &[Message]) -> Result<String, String> {
            let mut q = self.0.lock().unwrap();
            if q.is_empty() { Err("the model has nothing more to say".into()) } else { Ok(q.remove(0)) }
        }
    }

    /// The person's story library and preferences are one folder for the whole test process: the tests that use them take turns and leave it as found.
    static SERIAL: Mutex<()> = Mutex::new(());

    struct Fix {
        port: CoreTalesPort,
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    impl Fix {
        fn clean(&self) {
            let store = Old::story_store(&self.port.cx);
            for e in store.list() {
                let _ = store.delete(&e.id);
            }
            let _ = store.save_prefs(&iyakki_story_kit::Prefs::default());
        }
    }

    impl std::ops::Deref for Fix {
        type Target = CoreTalesPort;
        fn deref(&self) -> &CoreTalesPort {
            &self.port
        }
    }

    impl std::ops::DerefMut for Fix {
        fn deref_mut(&mut self) -> &mut CoreTalesPort {
            &mut self.port
        }
    }

    impl Drop for Fix {
        fn drop(&mut self) {
            self.clean();
        }
    }

    fn port_with(tag: &str, says: &[&str]) -> Fix {
        let turn = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let chat = Arc::new(Scripted(Mutex::new(says.iter().map(|s| s.to_string()).collect())));
        let f = Fix { port: CoreTalesPort::new(&crate::apps::tests::cx_with_admin_store_chat(tag, chat)), _turn: turn };
        f.clean();
        f
    }

    fn wait_done(p: &mut CoreTalesPort) -> Writing {
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.write_state() {
            Writing::Working(_) => Err("still writing".to_string()),
            other => Ok(other),
        })
    }

    const STORY: &str = "# The Moon Boat\n\nA boy found a boat made of moonlight.\n\nHe sailed away.";
    const SHORTER: &str = "# The Moon Boat\n\nA boy sailed a boat of moonlight.";

    #[test]
    fn the_writer_is_chosen_from_the_list_kept_between_runs_and_refused_in_words_when_it_is_not_there() {
        let mut p = port_with("tales-sdk-models", &[]);
        let list = p.models();
        assert_eq!((list[0].id.as_str(), list[0].label.as_str(), list[0].agent), ("", "Default chat model", false));
        assert_eq!(p.model(), "", "the chat's model until the person chooses");
        assert!(p.set_model("model:nobody/nothing").unwrap_err().contains("not in the list"));
        assert!(p.set_model("agent:not-an-agent").is_err());
        p.set_model("").unwrap();
        // a provider the person set up becomes a choice; an agent too, when it is set up
        p.cx.settings().lock().unwrap().update(|s| {
            let mut pr = iyakki_shared::providers::ProviderCfg::new("home", iyakki_provider_kind::Kind::Ollama);
            pr.models = vec!["qwen3".into()];
            s.providers.push(pr);
        }).unwrap();
        let list = p.models();
        let m = list.iter().find(|m| m.id == "model:home/qwen3").expect("the model of the provider is listed");
        assert_eq!((m.label.as_str(), m.agent), ("qwen3 \u{b7} home", false));
        p.set_model("model:home/qwen3").unwrap();
        assert_eq!(p.model(), "model:home/qwen3");
        assert_eq!(Old::story_store(&p.cx).load_prefs().model, Some(ModelChoice { provider: "home".into(), model: "qwen3".into() }), "the choice is kept in the story preferences");
        p.set_model("").unwrap();
        assert_eq!(p.model(), "");
    }

    #[test]
    fn the_two_preferences_are_kept_in_the_story_preferences_of_the_person() {
        let mut p = port_with("tales-sdk-prefs", &[]);
        let first = p.prefs();
        assert_eq!(first, Prefs { autosave: true, read_when_written: true }, "the defaults of the usual screen");
        p.set_prefs(&Prefs { autosave: false, read_when_written: true }).unwrap();
        assert_eq!(p.prefs(), Prefs { autosave: false, read_when_written: true });
        let stored = Old::story_store(&p.cx).load_prefs();
        assert!(!stored.auto_save && stored.read_while_writing && stored.options == StoryOptions::default(), "the other preferences are left alone");
    }

    #[test]
    fn a_saved_story_is_revised_by_a_request_the_old_text_stays_as_a_version_and_going_back_is_a_version_too() {
        let mut p = port_with("tales-sdk-revise", &[SHORTER]);
        let e = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert_eq!(p.versions(&e.id).iter().map(|v| (v.n, v.request.as_str())).collect::<Vec<_>>(), [(1, "")], "a saved story starts with its first text");
        p.revise(&e.id, "make it shorter").unwrap();
        let Writing::Done(st) = wait_done(&mut p) else { panic!("the revision was not written") };
        assert_eq!(st.title, "The Moon Boat");
        assert_eq!(st.words(), parse_story(SHORTER, true).words(), "the story as kept is the new text");
        let v = p.versions(&e.id);
        assert_eq!(v.iter().map(|x| (x.n, x.request.as_str())).collect::<Vec<_>>(), [(1, "make it shorter"), (2, "")], "the request is what replaced the first text");
        assert!(v[0].words > v[1].words, "the first text is the longer one: {v:?}");
        assert_eq!(p.open(&e.id).unwrap().1.words(), v[1].words, "the story in the library is the new text");
        let _ = p.write_state();
        assert_eq!(p.versions(&e.id).len(), 2, "asking again does not keep it twice");
        let back = p.restore(&e.id, 1).unwrap();
        assert_eq!(back.words(), v[0].words);
        let v = p.versions(&e.id);
        assert_eq!(v.len(), 3, "going back is a version too, so it can be undone");
        assert_eq!(v[1].request, "Go back to version 1");
        assert_eq!(p.open(&e.id).unwrap().1.words(), back.words());
        assert!(p.restore(&e.id, 9).is_err());
    }

    #[test]
    fn a_revision_that_fails_or_finds_no_story_changes_nothing_and_says_so() {
        let mut p = port_with("tales-sdk-revise-fail", &[]);
        let e = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert!(p.revise("nope", "make it shorter").is_err(), "a story that is not there");
        assert!(p.revise(&e.id, "x").is_err(), "a request too short to mean anything");
        p.revise(&e.id, "make it shorter").unwrap();
        match wait_done(&mut p) {
            Writing::Failed(w) => assert!(w.starts_with("The story was not changed: "), "{w}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(p.versions(&e.id).len(), 1);
        assert_eq!(p.open(&e.id).unwrap().1.words(), parse_story(STORY, true).words());
    }

    #[test]
    fn a_chosen_coding_agent_that_is_not_set_up_is_said_in_words_and_nothing_is_written_by_another_model() {
        let mut p = port_with("tales-sdk-agent", &[STORY]);
        let mut prefs = Old::story_store(&p.cx).load_prefs();
        prefs.agent = Some("gone-agent".into());
        Old::story_store(&p.cx).save_prefs(&prefs).unwrap();
        assert_eq!(p.model(), "", "an agent that is not set up any more is not shown as chosen");
        let e = p.write_start(&StoryOptions { topic: "a fox".into(), ..StoryOptions::default() }).unwrap_err();
        assert!(e.contains("not set up any more") && e.contains("Choose another writer"), "{e}");
        assert_eq!(p.write_state(), Writing::Idle, "nothing started");
        let saved = p.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        assert!(p.revise(&saved.id, "make it shorter").unwrap_err().contains("not set up any more"));
    }

    /// 2026-12-16 (owner, Lenovo; written before the code): the writer chooser offers the agents the chat chip offers, one row for each agent and model
    /// (`Claude Code · Sonnet`), and picking one keeps the agent and its model for the stories. Over the real services of the test, Claude Code switched on.
    #[test]
    fn the_writer_chooser_offers_the_agents_and_models_of_the_chat_chip_and_a_pick_keeps_both() {
        let mut p = port_with("tales-sdk-agentpick", &[]);
        // the core of the test lists what the chat chip lists: the rows of Claude Code and of Copilot (the same `Choice::model` rows the real host builds)
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        core.assistant_fake().add_model(iyakki_core_api::assistant::Choice::model("ext/claude-code/sonnet", "Claude Code", "Sonnet", 0, "documented list", false));
        p.port.cx.0.core = core;
        let rows = p.models();
        let row = rows.iter().find(|m| m.id.starts_with("agent:claude-code/")).unwrap_or_else(|| panic!("no agent model row: {:?}", rows.iter().map(|m| (&m.id, &m.label)).collect::<Vec<_>>()));
        assert!(row.agent && row.label.starts_with("Claude Code \u{b7} "), "{}", row.label);
        let (id, label) = (row.id.clone(), row.label.clone());
        assert!(rows.iter().any(|m| m.id == "agent:claude-code"), "the agent's own choice of model stays a row");
        p.set_model(&id).unwrap();
        let prefs = Old::story_store(&p.cx).load_prefs();
        assert_eq!(prefs.agent.as_deref(), Some("claude-code"));
        assert_eq!(format!("agent:claude-code/{}", prefs.agent_model), id, "{label}");
        assert_eq!(p.model(), id);
        p.set_model("agent:claude-code").unwrap();
        assert_eq!(Old::story_store(&p.cx).load_prefs().agent_model, "", "the plain agent row leaves the model to the agent");
    }

    /// 2026-12-17 (owner, Lenovo; written before the code): the person's chat model is GitHub Copilot (the Chat app's own key), no Tales override. Tales must write
    /// with it, not say "No model yet", and the first row of the list names it ("Default chat model (GitHub Copilot . Claude Haiku 4.5)").
    #[test]
    fn with_no_override_tales_uses_the_chat_model_the_person_chose_even_when_it_is_a_copilot_agent() {
        let mut p = port_with("tales-sdk-defaultchat", &[]);
        let user = p.port.cx.session.user.clone();
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        core.assistant_fake().add_model(iyakki_core_api::assistant::Choice::model("ext/copilot/claude-haiku-4.5", "GitHub Copilot", "Claude Haiku 4.5", 0, "", false));
        p.port.cx.0.core = core;
        assert!(p.port.cx.settings().lock().unwrap().get().chat.is_none(), "no model of the old settings");
        assert!(p.write_ready().is_err(), "nothing chosen yet: the person has to choose");
        p.port.cx.core.app_data().set(&user, crate::apps::sdk_apps::CHAT_APP, crate::apps::chat_sdk::MODEL_KEY, "ext/copilot/claude-haiku-4.5").unwrap();
        assert_eq!(p.write_ready(), Ok(()), "the chat's Copilot model is a writing model");
        let rows = p.models();
        assert_eq!(rows[0].id, "");
        assert_eq!(rows[0].label, "Default chat model (GitHub Copilot \u{b7} Claude Haiku 4.5)");
        assert_eq!(p.model(), "", "no override");
    }

    /// 2026-12-17 (written before the code): with nothing set up anywhere the sentence says where to go, once.
    #[test]
    fn with_no_model_anywhere_the_sentence_names_settings_models() {
        let mut p = port_with("tales-sdk-nomodel", &[]);
        p.port.cx.0.core = Arc::new(iyakki_core_fake::FakeCore::new());
        let e = p.write_ready().unwrap_err();
        assert!(e.contains("Settings > Models") && !e.contains("Model button"), "{e}");
        assert_eq!(p.models()[0].label, "Default chat model");
    }

    #[test]
    fn the_tile_opens_the_tales_app_and_names_it_like_the_usual_screen() {
        let t = TalesTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Tales", false));
    }
    /// F-SDK-7450 and F-SDK-3110 (real part): the REAL Tales app (its chat tools) over the REAL shell port and the REAL story store on disk. Only the writing model is
    /// scripted. A story is written, kept and drawn through the tools; then a SECOND app over the same person's store (as after a restart) finds the story, its pictures
    /// (files on disk, decoded to pixels) and the chosen writing model. Not covered: a real writing model, a real picture model, the sound of a reading.
    #[test]
    fn the_real_tales_app_writes_keeps_and_draws_through_its_tools_and_a_second_app_finds_it_all_on_disk() {
        let p = port_with("tales-sdk-real-app", &[STORY, "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No."]);
        let cx = p.port.cx.clone();
        let run = |app: &mut iyakki_app_tales::TalesApp, t: &str, a: &str| iyakki_ui_sdk::app::UiApp::run_tool(app, t, a);
        let mut app = iyakki_app_tales::TalesApp::new(Box::new(CoreTalesPort::new(&cx)));
        assert!(Old::story_store(&cx).list().is_empty(), "the library starts empty");
        // the story is kept through the port (the writing model is the one part made up: the writer needs a model set up on the machine)
        let mut keeper = CoreTalesPort::new(&cx);
        let kept = keeper.save(&parse_story(STORY, true), &StoryOptions { topic: "a boat".into(), ..StoryOptions::default() }).unwrap();
        let list = run(&mut app, "tales_library_list", "{}").unwrap();
        run(&mut app, "tales_open", &format!(r#"{{"id":"{}"}}"#, kept.id)).unwrap();
        assert!(run(&mut app, "tales_story_text", "{}").unwrap().contains("He sailed away."));
        let id = list.split(':').next().unwrap().to_string();
        assert_eq!(id, kept.id);
        assert!(Old::story_store(&cx).list().iter().any(|e| e.id == id), "the story is in the store on disk: {list}");
        assert!(run(&mut app, "tales_pictures", &format!(r#"{{"id":"{id}"}}"#)).unwrap().contains("no pictures"));
        run(&mut app, "tales_pictures_make", &format!(r#"{{"id":"{id}"}}"#)).unwrap();
        let kept = Old::story_store(&cx).load_pictures(&id);
        assert_eq!(kept.len(), 1);
        assert!(String::from_utf8_lossy(&kept[0].bytes).contains("<svg"), "a drawing is kept, not a sentence");
        // a provider the person set up, chosen as the writer through the tool
        cx.settings().lock().unwrap().update(|s| {
            let mut pr = iyakki_shared::providers::ProviderCfg::new("home", iyakki_provider_kind::Kind::Ollama);
            pr.models = vec!["qwen3".into()];
            s.providers.push(pr);
        }).unwrap();
        let mut again = iyakki_app_tales::TalesApp::new(Box::new(CoreTalesPort::new(&cx)));
        assert!(run(&mut again, "tales_model_set", r#"{"id":"model:nobody/none"}"#).is_err());
        run(&mut again, "tales_model_set", r#"{"id":"model:home/qwen3"}"#).unwrap();
        drop(app);
        drop(again);
        // a second app, as after a restart: the story, the picture and the writer are all found again from disk
        let mut later = iyakki_app_tales::TalesApp::new(Box::new(CoreTalesPort::new(&cx)));
        assert!(run(&mut later, "tales_library_list", "{}").unwrap().contains(&id));
        let pics = run(&mut later, "tales_pictures", &format!(r#"{{"id":"{id}"}}"#)).unwrap();
        assert!(pics.contains("drawn") && pics.contains("built-in"), "{pics}");
        assert!(run(&mut later, "tales_models", "{}").unwrap().contains("model:home/qwen3: qwen3"), "the list names the model the person set up");
        assert!(run(&mut later, "tales_models", "{}").unwrap().lines().any(|l| l.contains("model:home/qwen3") && l.contains("[in use]")), "the chosen writer is kept between runs");
        drop(later);
    }

    /// 2026-12-16 (Lenovo): the story the model wrote was not in the Tales Library. After the model-facing save tool the story is in `tales_library_list`, in the
    /// Library data the screen reads (the same port), and the app can draw its pictures. Real story store over a temp folder; the screen call is recorded.
    #[test]
    fn a_story_saved_by_the_chat_tool_is_in_the_tales_library_the_screen_reads_and_can_be_drawn() {
        use iyakki_chatrun::apps::chat_tales_add::{entries_with, Desk};
        let p = port_with("tales-sdk-chatadd", &[STORY, "No.", "No.", "No.", "No.", "No.", "No.", "No.", "No."]);
        let cx = p.port.cx.clone();
        let store = Old::story_store(&cx);
        let shown: Arc<Mutex<Vec<String>>> = Arc::default();
        let (s2, st) = (shown.clone(), store.clone());
        let env_root = iyakki_testkit::TestRoot::new("tales");
        let env = iyakki_chatrun::apps::chat_settings::Env { dir: env_root.path().to_path_buf(), user: "admin".into(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let desk = Desk { store: Arc::new(move || Some(st.clone())), tales_allowed: true, now: Arc::new(|| 1_700_000_000), read: Arc::new(|_| Err("no files".into())), show: Arc::new(move |id| { s2.lock().unwrap().push(id.to_string()); Ok(()) }) };
        let tool = entries_with(&env, desk).remove(0);
        let said = (tool.call)(&serde_json::json!({"title": "The Adopted City", "text": STORY})).unwrap();
        assert!(said.contains("Added 'The Adopted City'"), "{said}");
        let id = shown.lock().unwrap()[0].clone();
        let mut app = iyakki_app_tales::TalesApp::new(Box::new(CoreTalesPort::new(&cx)));
        let list = iyakki_ui_sdk::app::UiApp::run_tool(&mut app, "tales_library_list", "{}").unwrap();
        assert!(list.contains(&id) && list.contains("The Adopted City"), "tales_library_list: {list}");
        let mut port = CoreTalesPort::new(&cx);
        assert!(port.library().iter().any(|e| e.id == id && e.title == "The Adopted City"), "the Library data the screen reads");
        iyakki_ui_sdk::app::UiApp::run_tool(&mut app, "tales_pictures_make", &format!(r#"{{"id":"{id}"}}"#)).unwrap();
        assert!(!store.load_pictures(&id).is_empty(), "its pictures can be drawn after the save");
    }
}
