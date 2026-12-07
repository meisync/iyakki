//! TALES, the later additions (row F-SDK-1101): the hints read out of the idea as chips the person may remove, the writing model chosen from a list (an external
//! coding agent among them, said to run outside the system), two preferences (keep a story when it is written, read it aloud when it is written), a saved story changed
//! by a request with its earlier texts kept as versions that can be gone back to, the pictures of a story listed and redrawn one at a time, and the sound saved with a story
//! played again. A child of the app's module; everything the system does comes through the [`TalesPort`].

use super::*;

/// The widest and tallest a picture is drawn on the story page, in the design units of the metrics.
const PIC_MAX_W: f32 = 360.0;
const PIC_MAX_H: f32 = 240.0;
/// The picture log shows this many of the last lines.
const PIC_LOG_LINES: usize = 6;

/// The most chips of hints and the most pictures that take a tap.
const MAX_HINTS: u32 = 8;
const MAX_PICS: u32 = 20;
/// The words of the two preferences.
const PREF_WORDS: [&str; 2] = ["Keep a story when it is written", "Read a story aloud when it is written"];

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn obj(props: &str, required: &str) -> String {
    format!("{{\"type\":\"object\",\"properties\":{props},\"required\":[{required}]}}")
}

/// The tools of the later additions. Reads are free; a choice that changes what is written, kept, drawn or played asks.
pub(crate) fn tools_more() -> Vec<ToolSpec> {
    let id = "{\"id\":{\"type\":\"string\"}}";
    vec![
        ToolSpec::new("tales_hints", "Say what the idea suggests (a length, a language, a kind of story, a tone) that the Write tab would use", &obj("{\"idea\":{\"type\":\"string\"}}", "\"idea\""), false),
        ToolSpec::new("tales_models", "List the writing models the person may choose from and the one in use", &obj("{}", ""), false),
        ToolSpec::new("tales_model_set", "Choose the writing model (id from tales_models); an external coding agent runs outside the system", &obj(id, "\"id\""), true),
        ToolSpec::new("tales_prefs", "Say the two preferences: keep a story when it is written, read it aloud when it is written", &obj("{}", ""), false),
        ToolSpec::new("tales_prefs_set", "Set the preferences: autosave and read_when_written (true or false)", &obj("{\"autosave\":{\"type\":\"boolean\"},\"read_when_written\":{\"type\":\"boolean\"}}", ""), true),
        ToolSpec::new("tales_revise", "Ask the writing model to change a saved story (id) as requested; the old text is kept as a version", &obj("{\"id\":{\"type\":\"string\"},\"request\":{\"type\":\"string\"}}", "\"id\",\"request\""), true),
        ToolSpec::new("tales_versions", "List the earlier texts of a saved story (id), oldest first", &obj(id, "\"id\""), false),
        ToolSpec::new("tales_version_restore", "Go back to an earlier text of a saved story (id, n from tales_versions); the text now becomes a version too", &obj("{\"id\":{\"type\":\"string\"},\"n\":{\"type\":\"integer\"}}", "\"id\",\"n\""), true),
        ToolSpec::new("tales_pictures", "List the pictures of a saved story (id)", &obj(id, "\"id\""), false),
        ToolSpec::new("tales_pictures_make", "Draw the pictures of a saved story (id)", &obj(id, "\"id\""), true),
        ToolSpec::new("tales_picture_redraw", "Draw one picture of a saved story again (id, n)", &obj("{\"id\":{\"type\":\"string\"},\"n\":{\"type\":\"integer\"}}", "\"id\",\"n\""), true),
        ToolSpec::new("tales_audio_play", "Play the sound saved with a story (id)", &obj(id, "\"id\""), true),
    ]
}

impl TalesApp {
    // ---- hints
    /// Look at the idea again: what it suggests, without what the person removed.
    pub(crate) fn refresh_hints(&mut self) {
        let idea = self.idea.text();
        if idea.trim().is_empty() {
            self.dismissed.clear();
            self.hints.clear();
            return;
        }
        let all = self.port.hints(&idea);
        self.hints = all.into_iter().filter(|h| !self.dismissed.contains(&h.said)).collect();
    }

    /// What the idea suggests, as (kind, value, the words it came from).
    pub fn hint_chips(&self) -> Vec<(String, String, String)> {
        self.hints.iter().map(|h| (h.kind.clone(), h.value.clone(), h.said.clone())).collect()
    }

    /// The suggestions that the person has not chosen against: the options that the choice strips did not set themselves.
    pub(crate) fn apply_hints(&self, o: &mut StoryOptions) {
        for h in &self.hints {
            match h.kind.as_str() {
                "Length" if !self.explicit[2] => {
                    if let Some(l) = Length::ALL.iter().find(|l| l.label() == h.value) {
                        o.length = *l;
                    }
                }
                "Kind" if !self.explicit[1] => {
                    if let Some(g) = Genre::ALL.iter().find(|g| g.label() == h.value) {
                        o.genre = *g;
                    }
                }
                "Tone" if !self.explicit[3] => {
                    if let Some(t) = Tone::ALL.iter().find(|t| t.label() == h.value) {
                        o.tone = *t;
                    }
                }
                "Language" if !self.explicit[4] => o.language = h.value.clone(),
                _ => {}
            }
        }
    }

    /// Take a suggestion away: it is not used and not shown again for these words.
    pub fn dismiss_hint(&mut self, i: usize) {
        if let Some(h) = self.hints.get(i).cloned() {
            self.dismissed.push(h.said);
            self.refresh_hints();
        }
    }

    /// A choice strip changed by a key: the person chose, so the idea's suggestion for it no longer applies.
    pub(crate) fn strip_key(&mut self, k: UiKey) -> bool {
        let which = if self.audience.key(k) {
            0
        } else if self.genre.key(k) {
            1
        } else if self.length.key(k) {
            2
        } else if self.tone.key(k) {
            3
        } else {
            return false;
        };
        self.explicit[which] = true;
        true
    }

    // ---- the model and the preferences
    pub fn model_label(&self) -> String {
        self.models.iter().find(|m| m.id == self.model_id).map(|m| m.label.clone()).unwrap_or_default()
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    /// F-SDK-8900: the writing models as typed choices of the SDK chooser: a core model `model:<provider>/<name>` sits under its provider, a coding agent under
    /// "Coding agents" (it runs outside the system), the plain rows (the chat's model, a fake's) have no provider and the chooser places them by their label.
    pub(crate) fn model_choices(models: &[Model]) -> Vec<iyakki_ui_sdk::assistant::Choice> {
        models
            .iter()
            .map(|m| {
                let mut c = iyakki_ui_sdk::assistant::Choice::new(&m.id, &m.label);
                if m.agent {
                    c.provider = "Coding agents".into();
                    c.name = m.label.clone();
                    c.label = format!("Coding agents \u{b7} {} \u{b7} outside the system", m.label);
                } else if let Some((provider, name)) = m.id.strip_prefix("model:").and_then(|r| r.split_once('/')) {
                    c.provider = provider.into();
                    c.name = name.into();
                }
                c
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn model_choices_for_test(&self, models: &[Model]) -> Vec<iyakki_ui_sdk::assistant::Choice> {
        Self::model_choices(models)
    }

    pub fn open_models(&mut self) {
        if self.models.is_empty() {
            self.say(iyakki_ui_sdk::tales::NO_MODELS, false);
            return;
        }
        let choices = Self::model_choices(&self.models);
        let at = self.models.iter().position(|m| m.id == self.model_id).unwrap_or(0);
        let first = self.models[0].label.clone();
        if !self.picker.open_named(&choices, at, &first, false) {
            let note = self.picker.note().to_string();
            self.say(note, false);
        }
    }

    /// Whether the model chooser is open (it has the keys, the typing and the wheel).
    pub fn model_picker_open(&self) -> bool {
        self.picker.is_open()
    }

    /// The chooser has the keys, the typing, the wheel and its own taps while it is open; a pick chooses that writing model.
    pub(crate) fn picker_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(k) => {
                self.picker.key(*k);
            }
            UiEvent::KeyMod(k, m) => {
                self.picker.key_mod(*k, *m);
            }
            UiEvent::Text(t) => self.picker.text(t),
            UiEvent::Wheel(d) => self.picker.wheel(*d),
            UiEvent::Action(a) => {
                self.picker.action(*a);
            }
            _ => {}
        }
        use iyakki_ui_sdk::modelpicker::Pick;
        if let Some(Pick::Choice(id) | Pick::Model(id)) = self.picker.take_pick() {
            if let Some(i) = self.models.iter().position(|m| m.id == id) {
                self.choose_model(i);
            }
        }
        Flow::Stay
    }

    pub fn choose_model(&mut self, i: usize) {
        let Some(m) = self.models.get(i).cloned() else { return };
        match self.port.set_model(&m.id) {
            Ok(()) => {
                self.model_id = m.id;
                let note = if m.agent { " It runs outside the system, so your idea leaves it." } else { "" };
                self.say(format!("Stories are written with {}.{note}", m.label), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn toggle_pref(&mut self, which: usize) {
        let mut p = self.prefs.clone();
        if which == 0 {
            p.autosave = !p.autosave;
        } else {
            p.read_when_written = !p.read_when_written;
        }
        match self.port.set_prefs(&p) {
            Ok(()) => {
                let on = if which == 0 { p.autosave } else { p.read_when_written };
                self.say(format!("{}: {}.", PREF_WORDS[which], on_off(on)), true);
                self.prefs = p;
            }
            Err(e) => self.say(e, false),
        }
    }

    /// A story has just been written: keep it and read it when the person said so.
    pub(crate) fn after_written(&mut self) {
        let (autosave, read) = (self.prefs.autosave, self.prefs.read_when_written);
        if autosave && self.open.as_ref().is_some_and(|o| o.saved.is_none() && !o.story.blocks.is_empty()) {
            self.save();
        }
        if read && self.open.as_ref().is_some_and(|o| !o.story.blocks.is_empty()) && !self.state.active() && self.streamed.is_none() {
            self.play();
        }
    }

    // ---- a saved story: changed, versions, pictures, sound
    fn saved_id_open(&self) -> Option<String> {
        self.open.as_ref().and_then(|o| o.saved.as_ref().map(|e| e.id.clone()))
    }

    /// Look again at what belongs to the story on the page: its versions and its pictures.
    pub(crate) fn refresh_story_extras(&mut self) {
        match self.saved_id_open() {
            Some(id) if !self.models.is_empty() => {
                self.versions = self.port.versions(&id);
                self.pics = self.port.pictures(&id);
                // the pictures themselves, asked again each time the page looks again (a redrawn one is a new picture)
                self.pic_images = self.pics.iter().map(|p| self.port.picture_image(&id, p.n)).collect();
                self.pic_log = self.port.picture_log(&id);
            }
            _ => {
                self.versions.clear();
                self.pics.clear();
                self.pic_images.clear();
                self.pic_log.clear();
            }
        }
    }

    pub fn versions_len(&self) -> usize {
        self.versions.len()
    }

    pub fn pictures(&self) -> &[PictureInfo] {
        &self.pics
    }

    pub fn open_revise(&mut self) {
        if self.saved_id_open().is_none() || self.models.is_empty() {
            self.say("Only a saved story can be changed. Save it first.", false);
            return;
        }
        if self.is_writing() {
            self.say("The model is still writing.", false);
            return;
        }
        let form = ModalForm::new(A_FORM, "Change the story").with_submit("Change").text("What should change?", "", "for example: make it shorter, or end it happily").required();
        self.form = Some(form);
    }

    pub fn start_revise(&mut self, request: &str) {
        let Some(id) = self.saved_id_open() else { return };
        match self.port.revise(&id, request) {
            Ok(()) => {
                self.stop_reading();
                self.revising = Some(id);
                if let Some(o) = self.open.as_mut() {
                    o.writing = true;
                }
                self.say("The model is changing the story.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// The model has finished a change: the story is read from the library again.
    pub(crate) fn after_revision(&mut self) {
        let Some(id) = self.revising.take() else { return };
        match self.port.open(&id) {
            Ok((entry, story)) => {
                if let Some(o) = self.open.as_mut() {
                    o.story = story;
                    o.saved = Some(entry);
                    o.writing = false;
                }
                self.library = self.port.library();
                self.refresh_story_extras();
                self.say("The story was changed. The text before is kept: Versions lists it.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn open_versions(&mut self) {
        if self.versions.is_empty() {
            self.say("This story has no earlier text.", false);
            return;
        }
        let labels: Vec<String> = self.versions.iter().map(|v| format!("Version {}: {} ({} words)", v.n, v.request, v.words)).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.dlg = Some(Dialog::choose(A_DIALOG, "Go back to", &refs));
        self.modal = Some(Modal::Versions);
    }

    pub fn restore_version(&mut self, i: usize) {
        let (Some(id), Some(v)) = (self.saved_id_open(), self.versions.get(i).cloned()) else { return };
        match self.port.restore(&id, v.n) {
            Ok(story) => {
                if let Some(o) = self.open.as_mut() {
                    o.story = story;
                }
                self.library = self.port.library();
                self.refresh_story_extras();
                self.say(format!("Went back to version {}. The text before is a version too.", v.n), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn make_pictures(&mut self) {
        let Some(id) = self.saved_id_open() else { return };
        match self.port.pictures_make(&id) {
            Ok(t) => {
                self.refresh_story_extras();
                self.say(t, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn redraw_picture(&mut self, n: usize) {
        let Some(id) = self.saved_id_open() else { return };
        match self.port.picture_redraw(&id, n) {
            Ok(t) => {
                self.refresh_story_extras();
                self.say(t, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn play_audio(&mut self) {
        let Some(id) = self.saved_id_open() else { return };
        match self.port.audio_play(&id) {
            Ok(()) => {
                self.job = self.story_text();
                self.state = self.port.read_state();
                self.say("Playing the saved sound.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Open a saved story by its id (the tools name stories by id).
    fn open_by_id(&mut self, id: &str) -> Result<(), String> {
        self.look();
        let i = self.library.iter().position(|e| e.id == id).ok_or("There is no saved story with that id.")?;
        self.sel = i;
        self.open_entry(i);
        if self.saved_id_open().as_deref() == Some(id) {
            Ok(())
        } else {
            Err(self.msg.as_ref().map_or("The story could not be opened.".to_string(), |m| m.0.clone()))
        }
    }

    // ---- events
    pub(crate) fn extras_action(&mut self, a: u32) -> bool {
        if (A_HINT..A_HINT + MAX_HINTS).contains(&a) {
            self.dismiss_hint((a - A_HINT) as usize);
        } else if a == A_MODEL {
            self.open_models();
        } else if a == A_PREF || a == A_PREF + 1 {
            self.toggle_pref((a - A_PREF) as usize);
        } else if a == A_REVISE {
            self.open_revise();
        } else if a == A_VERSIONS {
            self.open_versions();
        } else if a == A_PICS {
            self.make_pictures();
        } else if a == A_AUDIO {
            self.play_audio();
        } else if (A_REDRAW..A_REDRAW + MAX_PICS).contains(&a) {
            self.redraw_picture((a - A_REDRAW) as usize);
        } else {
            return false;
        }
        true
    }

    pub(crate) fn form_event(&mut self, ev: &UiEvent) -> Flow {
        let Some(form) = self.form.as_mut() else { return Flow::Stay };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Cancel => self.form = None,
            FormEvent::Submit => {
                if let Some(f) = self.form.take() {
                    let request = f.value(0);
                    self.start_revise(&request);
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    // ---- drawing
    /// The suggestions from the idea, the model and the two preferences, between the language button and Create story.
    pub(crate) fn draw_write_extras(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, view_w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = y;
        if !self.hints.is_empty() {
            y = self.group(c, th, m, y, view_w, "Suggested from your idea");
            let labels: Vec<String> = self.hints.iter().map(|h| format!("{}: {} \u{b7} remove", h.kind, h.value)).collect();
            let specs: Vec<ButtonSpec> = labels.iter().enumerate().map(|(i, l)| ButtonSpec::new(l, A_HINT + i as u32, false)).collect();
            y = widgets::button_flow(c, th, m, Rect::new(0.0, y, view_w, 0.0), &specs).bottom + gap;
        }
        if !self.models.is_empty() {
            let labels = [format!("Model: {}", self.model_label()), format!("{}: {}", PREF_WORDS[0], on_off(self.prefs.autosave)), format!("{}: {}", PREF_WORDS[1], on_off(self.prefs.read_when_written))];
            let specs = [ButtonSpec::new(&labels[0], A_MODEL, false), ButtonSpec::new(&labels[1], A_PREF, false), ButtonSpec::new(&labels[2], A_PREF + 1, false)];
            y = widgets::button_flow(c, th, m, Rect::new(0.0, y, view_w, 0.0), &specs).bottom + gap;
        }
        y
    }

    /// The buttons of a saved story that the later additions give: change it, its versions, its pictures, its saved sound.
    pub(crate) fn story_extra_buttons(&self) -> Vec<(String, u32, bool)> {
        let Some(o) = self.open.as_ref() else { return Vec::new() };
        let Some(e) = o.saved.as_ref() else { return Vec::new() };
        if self.models.is_empty() {
            return Vec::new();
        }
        let mut v = vec![("Change it".to_string(), A_REVISE, !o.writing)];
        if !self.versions.is_empty() {
            v.push((format!("Versions ({})", self.versions.len()), A_VERSIONS, true));
        }
        if self.pics.is_empty() {
            v.push(("Make pictures".to_string(), A_PICS, !o.writing));
        }
        if e.has_audio {
            v.push(("Play saved sound".to_string(), A_AUDIO, !self.state.active()));
        }
        v
    }

    /// F-SDK-3111: the cover: the first picture of the story, when the port gives its pixels, drawn above the title at the size a picture of the list has. Returns the `y` under it
    /// (unchanged when there is none). The list does not draw that picture again.
    pub(crate) fn draw_cover(&self, c: &mut dyn Canvas, m: &Metrics, y: f32, view_w: f32) -> f32 {
        let Some(img) = self.pic_images.first().and_then(Option::as_ref).filter(|i| i.width > 0 && i.height > 0) else { return y };
        let w = view_w.min(m.font(PIC_MAX_W)).max(1.0);
        let h = (w * img.height as f32 / img.width as f32).min(m.font(PIC_MAX_H));
        let w = (h * img.width as f32 / img.height as f32).min(w);
        c.image(Rect::new(0.0, y, w, h), img);
        y + h + m.gap(Space::Md)
    }

    /// The pictures of the story, one line each with a Redraw button.
    pub(crate) fn draw_pictures(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, view_w: f32) -> f32 {
        if self.pics.is_empty() {
            return y;
        }
        let gap = m.gap(Space::Md);
        let mut y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Bold, "Pictures", 1) + m.gap(Space::Xs);
        // F-SDK-3111: how much of the story the pictures cover (a picture for a paragraph, at most one each)
        let paras = self.open.as_ref().map_or(0, |o| o.story.blocks.iter().filter(|b| matches!(b, iyakki_ui_sdk::tales::Block::Para(_))).count());
        let cover = format!("{} picture{} for {} paragraph{}: {} of the story is covered by pictures.", self.pics.len(), if self.pics.len() == 1 { "" } else { "s" }, paras, if paras == 1 { "" } else { "s" }, if paras == 0 { "none".to_string() } else { format!("{}%", (self.pics.len().min(paras) * 100 / paras)) });
        y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Regular, &cover, 2) + m.gap(Space::Xs);
        for (k, p) in self.pics.iter().enumerate() {
            // F-SDK-3111: the picture itself above its caption, as wide as the page allows (at most PIC_MAX_W) and kept in proportion; the first one is the cover
            if let Some(img) = self.pic_images.get(k).and_then(Option::as_ref).filter(|i| i.width > 0 && i.height > 0 && k > 0) {
                let w = view_w.min(m.font(PIC_MAX_W)).max(1.0);
                let h = (w * img.height as f32 / img.width as f32).min(m.font(PIC_MAX_H));
                let w = (h * img.width as f32 / img.height as f32).min(w);
                c.image(Rect::new(0.0, y, w, h), img);
                y += h + m.gap(Space::Xs);
            }
            let line = format!("{}. {} ({}, {})", p.n, p.caption, p.state, p.model);
            let lines = wrap(c, m.size(TypeRole::Body), TextStyle::Regular, &line, view_w).len();
            y = para(c, m, 0.0, y, view_w, TypeRole::Body, th.text, TextStyle::Regular, &line, lines.max(1)) + m.gap(Space::Xs);
        }
        let labels: Vec<String> = self.pics.iter().map(|p| format!("Redraw {}", p.n)).collect();
        let specs: Vec<ButtonSpec> = self.pics.iter().zip(labels.iter()).map(|(p, l)| ButtonSpec::new(l, A_REDRAW + p.n as u32, false)).collect();
        let mut y = widgets::button_flow(c, th, m, Rect::new(0.0, y, view_w, 0.0), &specs).bottom + gap;
        // F-SDK-3111: the log of what was done with the pictures, when the port keeps one
        if !self.pic_log.is_empty() {
            y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Bold, "Picture log", 1) + m.gap(Space::Xs);
            for line in self.pic_log.iter().rev().take(PIC_LOG_LINES).rev() {
                y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Regular, line, 2) + m.gap(Space::Xs);
            }
        }
        y
    }

    // ---- the tools
    fn said_or(&self, ok: &str) -> Result<String, String> {
        match &self.msg {
            Some((m, false)) => Err(m.clone()),
            Some((m, true)) => Ok(m.clone()),
            None => Ok(ok.to_string()),
        }
    }

    pub(crate) fn run_tool_more(&mut self, tool: &str, args: &Args) -> Result<String, String> {
        let id = args.str("id").map(str::trim).unwrap_or("").to_string();
        let need_id = || if id.is_empty() { Err("the story id is needed".to_string()) } else { Ok(()) };
        match tool {
            "tales_read_voices" | "tales_read_voice_set" => self.run_tool_player(tool, args),
            "tales_hints" => {
                let idea = args.str("idea").ok_or("the idea is needed")?;
                let h = self.port.hints(idea);
                if h.is_empty() {
                    return Ok("The idea suggests nothing.".into());
                }
                Ok(h.iter().map(|x| format!("{}: {} (from \"{}\")", x.kind, x.value, x.said)).collect::<Vec<_>>().join("; "))
            }
            "tales_models" => {
                if self.models.is_empty() {
                    return Err(iyakki_ui_sdk::tales::NO_MODELS.into());
                }
                Ok(self.models.iter().map(|m| format!("{}: {}{}{}", m.id, m.label, if m.agent { " (outside the system)" } else { "" }, if m.id == self.model_id { " [in use]" } else { "" })).collect::<Vec<_>>().join("\n"))
            }
            "tales_model_set" => {
                need_id()?;
                let i = self.models.iter().position(|m| m.id == id).ok_or_else(|| format!("There is no writing model \"{id}\"."))?;
                self.choose_model(i);
                self.said_or("Done.")
            }
            "tales_prefs" => Ok(format!("{}: {}. {}: {}.", PREF_WORDS[0], on_off(self.prefs.autosave), PREF_WORDS[1], on_off(self.prefs.read_when_written))),
            "tales_prefs_set" => {
                let (a, r) = (args.bool("autosave"), args.bool("read_when_written"));
                if a.is_none() && r.is_none() {
                    return Err("say autosave, read_when_written or both".into());
                }
                if a.is_some_and(|a| a != self.prefs.autosave) {
                    self.toggle_pref(0);
                }
                if r.is_some_and(|r| r != self.prefs.read_when_written) && self.msg.as_ref().is_none_or(|m| m.1) {
                    self.toggle_pref(1);
                }
                self.said_or("Nothing changed.")
            }
            "tales_revise" => {
                need_id()?;
                let request = args.str("request").unwrap_or("").to_string();
                self.open_by_id(&id)?;
                self.msg = None;
                self.start_revise(&request);
                self.said_or("The model is changing the story.")
            }
            "tales_versions" => {
                need_id()?;
                let v = self.port.versions(&id);
                if v.is_empty() {
                    return Ok("This story has no earlier text.".into());
                }
                Ok(v.iter().map(|x| format!("{}: {} ({} words)", x.n, x.request, x.words)).collect::<Vec<_>>().join("\n"))
            }
            "tales_version_restore" => {
                need_id()?;
                let n = args.uint("n").ok_or("the version number (n) is needed")? as usize;
                self.open_by_id(&id)?;
                self.msg = None;
                let i = self.versions.iter().position(|v| v.n == n).ok_or_else(|| format!("There is no version {n}."))?;
                self.restore_version(i);
                self.said_or("Done.")
            }
            "tales_pictures" => {
                need_id()?;
                let p = self.port.pictures(&id);
                if p.is_empty() {
                    return Ok("This story has no pictures yet.".into());
                }
                Ok(p.iter().map(|x| format!("{}: {} ({}, {})", x.n, x.caption, x.state, x.model)).collect::<Vec<_>>().join("\n"))
            }
            "tales_pictures_make" => {
                need_id()?;
                self.open_by_id(&id)?;
                self.msg = None;
                self.make_pictures();
                self.said_or("Done.")
            }
            "tales_picture_redraw" => {
                need_id()?;
                let n = args.uint("n").ok_or("the picture number (n) is needed")? as usize;
                self.open_by_id(&id)?;
                self.msg = None;
                self.redraw_picture(n);
                self.said_or("Done.")
            }
            "tales_audio_play" => {
                need_id()?;
                self.open_by_id(&id)?;
                self.msg = None;
                self.play_audio();
                self.said_or("Playing.")
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}
