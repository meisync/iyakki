//! LAB, the later additions (rows F-SDK-1060 to F-SDK-1062): two models side by side (the same words drawn by two picture models, or the same question put to two
//! vision models, one after the other), the VIDEO tab (frames of a video file, each put to a vision model; the honest line about video generation), a seed to reuse or
//! to renew, the pictures of the session as a strip of small ones, copying the words, the answer and the log, and clearing the log. A child of the app's module;
//! everything the system does comes through the [`LabPort`].

use super::*;
use iyakki_ui_sdk::lab::{video_line, Every, VideoJob, VideoOut, VideoPoll};

/// The ways of choosing frames the button offers, in turn.
const EVERY: [Every; 4] = [Every::Frames(4), Every::Frames(8), Every::Seconds(5), Every::Seconds(10)];
/// A small picture of the strip is this many control heights on a side; the strip shows at most this many.
const THUMB_SIDE: f32 = 2.0;
const MAX_THUMBS: usize = 12;
const A_COMPARE: u32 = 1000;
const A_REUSE: u32 = 1001;
const A_NEWSEED: u32 = 1002;
const A_COPY_PROMPT: u32 = 1003;
const A_COPY_ANSWER: u32 = 1004;
const A_COPY_LOG: u32 = 1005;
const A_CLEAR_LOG: u32 = 1006;
const A_VIDEO_FILE: u32 = 1007;
const A_EVERY: u32 = 1008;
const A_LOG_EARLIER: u32 = 1009;
const A_LOG_LATER: u32 = 1010;
const A_THUMB: u32 = 1100;

fn obj(props: &str, required: &str) -> String {
    format!("{{\"type\":\"object\",\"properties\":{props},\"required\":[{required}]}}")
}

/// The tools of the later additions: showing a picture of the session is free; choosing a second model, asking about a video, the seed, copying and clearing ask.
pub(crate) fn tools_more() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("lab_compare_set", "Choose a second model to compare with (kind picture or vision, a part of the model's name, or `none` to stop comparing); the next Generate or Ask runs both", &obj("{\"kind\":{\"type\":\"string\"},\"model\":{\"type\":\"string\"}}", "\"kind\",\"model\""), true),
        ToolSpec::new("lab_video_ask", "Take frames from a video file the person may read and ask the chosen vision model about each (every: `frames:8` or `seconds:5`)", &obj("{\"question\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"},\"every\":{\"type\":\"string\"}}", "\"question\",\"path\""), true),
        ToolSpec::new("lab_seed", "Reuse the seed of the picture on show, or go back to a new seed each time (action reuse or new)", &obj("{\"action\":{\"type\":\"string\"}}", "\"action\""), true),
        ToolSpec::new("lab_picture_show", "Show picture n of this session (1 is the oldest)", &obj("{\"n\":{\"type\":\"integer\"}}", "\"n\""), false),
        ToolSpec::new("lab_copy", "Put the words of the picture, the last answer or the log on the person's clipboard (what: words, answer or log)", &obj("{\"what\":{\"type\":\"string\"}}", "\"what\""), true),
        ToolSpec::new("lab_picture_source", "Choose where the picture for the Vision tab comes from: a file path, or `camera` or `clipboard` (`clipboard:2` is the second picture of the clipboard list, 1 is the newest; the person is asked to allow those on the screen every time, and picks the camera when there are several; a tool never grants them). The screen is parked", &obj("{\"source\":{\"type\":\"string\"}}", "\"source\""), true),
        ToolSpec::new("lab_log_clear", "Forget the session's log lines", &obj("{}", ""), true),
    ]
}

/// The second job of a pair: the same words or question, the other model, with only the options that model takes.
fn second_job(job: &Job, m2: &LabModel) -> Job {
    match job {
        Job::Picture(r) => Job::Picture(PictureRequest { provider: m2.provider.clone(), model: m2.model.clone(), negative: r.negative.clone().filter(|_| m2.takes_negative()), steps: r.steps.filter(|_| m2.takes_steps()), ..r.clone() }),
        Job::Vision(v) => Job::Vision(VisionJob { provider: m2.provider.clone(), model: m2.model.clone(), ..v.clone() }),
    }
}

impl LabApp {
    // ---- two models side by side
    /// The second model of a comparison, as (provider, model).
    pub fn compare(&self) -> Option<&(String, String)> {
        self.compare.as_ref()
    }

    /// The pictures of the last comparison, as numbers into the session's pictures.
    pub fn pair_pictures(&self) -> &[usize] {
        &self.pair_pics
    }

    pub fn pair_answers(&self) -> &[VisionOut] {
        &self.pair_answers
    }

    pub fn open_compare(&mut self) {
        let list = self.model_list();
        if list.len() < 2 {
            self.say("A comparison needs two models, and there is only one to choose from.", false);
            return;
        }
        let mut labels: Vec<String> = vec!["No comparison".into()];
        labels.extend(list.iter().map(LabModel::label));
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.dlg = Some(Dialog::choose(A_DIALOG, "Compare with", &refs));
        self.modal = Some(Modal::Compare);
    }

    pub fn pick_compare(&mut self, n: usize) {
        if n == 0 {
            self.compare = None;
            self.say("Comparing is off.", true);
            return;
        }
        if let Some(m) = self.model_list().get(n - 1) {
            self.compare = Some((m.provider.clone(), m.model.clone()));
            self.say(format!("The next run is made with {} too.", m.label()), true);
        }
    }

    /// Start a job; with a second model chosen, start the pair (the second runs when the first ends; one question about every computer that is not this one).
    pub(crate) fn begin_maybe_pair(&mut self, job: Job, m: LabModel) {
        let second = self.compare.clone().and_then(|(p, mm)| self.model_list().into_iter().find(|x| x.provider == p && x.model == mm)).filter(|m2| !(m2.provider == m.provider && m2.model == m.model));
        let Some(m2) = second else { return self.begin(job, &m) };
        self.pair_total = 2;
        self.pair_pics.clear();
        self.pair_answers.clear();
        self.queue = vec![second_job(&job, &m2)];
        let mut need = self.unapproved(&m);
        for x in self.unapproved(&m2) {
            if !need.iter().any(|n| n.0 == x.0) {
                need.push(x);
            }
        }
        if need.is_empty() {
            self.start(job);
            return;
        }
        let names: Vec<String> = need.iter().map(|(p, place)| format!("{p} ({place})")).collect();
        let what = if matches!(job, Job::Picture(_)) { "The words you typed" } else { "The picture and your question" };
        self.dlg = Some(Dialog::ask(A_DIALOG, "Send this to another computer?", &format!("{what} will be sent to {}. Nothing is sent until you say yes; the yes is kept for this session only.", names.join(", ")), "Send", false));
        self.modal = Some(Modal::Consent(need, job));
    }

    /// The first job of a pair ended: the second starts, or the pair is dropped when the first failed.
    pub(crate) fn after_poll(&mut self, failed: bool) {
        if failed {
            self.queue.clear();
            self.pair_total = 0;
        }
        if self.busy.is_none() && !self.queue.is_empty() {
            let next = self.queue.remove(0);
            self.start(next);
        }
    }

    // ---- the strip, the seed, copying
    pub fn show_picture(&mut self, n: usize) -> bool {
        if n < self.history.len() {
            self.shown = Some(n);
            return true;
        }
        false
    }

    pub fn reuse_seed(&mut self) {
        match self.shown.and_then(|i| self.history.get(i)) {
            Some(p) => {
                self.seed = p.seed.to_string();
                self.say(format!("The next picture uses seed {}.", p.seed), true);
            }
            None => self.say("There is no picture to take a seed from yet.", false),
        }
    }

    pub fn new_seed(&mut self) {
        self.seed.clear();
        self.say("Every picture gets a new seed.", true);
    }

    fn copy_text(&mut self, text: String, what: &str) {
        if text.trim().is_empty() {
            self.say(format!("There is nothing to copy: {what} is empty."), false);
            return;
        }
        match self.port.copy(&text) {
            Ok(m) => self.say(format!("{m} ({what})"), true),
            Err(e) => self.say(e, false),
        }
    }

    pub fn copy(&mut self, what: &str) {
        match what {
            "words" => self.copy_text(self.prompt.text(), "the words"),
            "answer" => {
                let t = self.answer.as_ref().map(|a| a.text.clone()).unwrap_or_default();
                self.copy_text(t, "the answer");
            }
            "log" => {
                self.log = self.port.log();
                self.copy_text(self.log.join("\n"), "the log");
            }
            _ => self.say("What to copy is the words, the answer or the log.", false),
        }
    }

    pub fn clear_log(&mut self) {
        match self.port.clear_log() {
            Ok(()) => {
                self.log = self.port.log();
                self.say("The log is empty.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    // ---- the video tab
    pub fn video_path(&self) -> &str {
        &self.video_path
    }

    pub fn video_out(&self) -> Option<&VideoOut> {
        self.video_out.as_ref()
    }

    pub fn every(&self) -> Every {
        EVERY[self.every_at % EVERY.len()]
    }

    pub(crate) fn open_video_file(&mut self) {
        self.file_for_video = true;
        let f = ModalForm::new(A_FORM, "Video file").with_submit("Use").with_note("A video in a folder you may read, for example Videos/clip.mp4. Frames are taken from it and each is put to the vision model.").path("Path", &self.video_path, "Videos/clip.mp4").required();
        self.modal = Some(Modal::File(f));
    }

    pub(crate) fn go_video(&mut self) {
        let question = clean_text(&self.question.text());
        if self.video_path.trim().is_empty() {
            self.say("Choose a video file first.", false);
            return;
        }
        if question.is_empty() {
            self.say("Type a question first, or take one of the four.", false);
            self.set_focus(Focus::Question);
            return;
        }
        let Some(m) = self.vision_model() else {
            self.say("No chat model is available that can see pictures. Models are installed in Settings \u{2192} Models.", false);
            return;
        };
        if let Err(e) = self.port.check_vision(&m.provider, &m.model) {
            self.say(e, false);
            return;
        }
        let job = VideoJob { provider: m.provider.clone(), model: m.model.clone(), question, path: self.video_path.trim().to_string(), every: self.every() };
        let need = self.unapproved(&m);
        if need.is_empty() {
            self.start_video_job(job);
            return;
        }
        let names: Vec<String> = need.iter().map(|(p, place)| format!("{p} ({place})")).collect();
        self.dlg = Some(Dialog::ask(A_DIALOG, "Send this to another computer?", &format!("Frames of the video and your question will be sent to {}. Nothing is sent until you say yes; the yes is kept for this session only.", names.join(", ")), "Send", false));
        self.modal = Some(Modal::VideoConsent(need, job));
    }

    pub(crate) fn consent_video_yes(&mut self) {
        let Some(Modal::VideoConsent(providers, job)) = self.modal.take() else { return };
        self.dlg = None;
        for (p, _) in providers {
            self.port.consent(&p);
            self.approved.insert(p);
        }
        self.start_video_job(job);
    }

    fn start_video_job(&mut self, job: VideoJob) {
        match self.port.start_video(&job) {
            Ok(()) => {
                self.busy = Some("Starting\u{2026}".into());
                self.video_running = true;
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn poll_video(&mut self) {
        match self.port.poll_video() {
            VideoPoll::Idle => {
                self.busy = None;
                self.video_running = false;
            }
            VideoPoll::Running(t) => self.busy = Some(t),
            VideoPoll::Done(r) => {
                self.busy = None;
                self.video_running = false;
                self.log = self.port.log();
                match r {
                    Ok(o) => {
                        self.say(format!("Answered for {} frames: {} on {}.", o.frames, o.model, o.provider), true);
                        self.video_out = Some(o);
                    }
                    Err(e) => self.say(e, false),
                }
            }
        }
    }

    // ---- events
    pub(crate) fn extras_action(&mut self, a: u32) -> bool {
        match a {
            A_COMPARE => self.open_compare(),
            A_REUSE => self.reuse_seed(),
            A_NEWSEED => self.new_seed(),
            A_COPY_PROMPT => self.copy("words"),
            A_COPY_ANSWER => self.copy("answer"),
            A_COPY_LOG => self.copy("log"),
            A_CLEAR_LOG => self.clear_log(),
            A_LOG_EARLIER => self.log_at = (self.log_at + LOG_LINES / 2).min(self.log.len().saturating_sub(LOG_LINES)),
            A_LOG_LATER => self.log_at = self.log_at.saturating_sub(LOG_LINES / 2),
            A_VIDEO_FILE => self.open_video_file(),
            A_EVERY => self.every_at = (self.every_at + 1) % EVERY.len(),
            a if (A_THUMB..A_THUMB + MAX_THUMBS as u32).contains(&a) => {
                let first = self.history.len().saturating_sub(MAX_THUMBS);
                self.show_picture(first + (a - A_THUMB) as usize);
            }
            _ => return false,
        }
        true
    }

    // ---- drawing
    fn compare_label(&self) -> String {
        match self.compare.as_ref().and_then(|(p, m)| self.model_list().into_iter().find(|x| &x.provider == p && &x.model == m)) {
            Some(m) => format!("Compare with: {}", m.label()),
            None => "Compare with: none".to_string(),
        }
    }

    /// The buttons and results the Picture tab gets from the later additions.
    /// The Compare, seed and Copy words buttons: controls, so they sit in the controls' column.
    pub(crate) fn draw_picture_compare(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let compare = self.compare_label();
        let has = self.shown.is_some();
        let specs = [
            ButtonSpec { enabled: self.model_list().len() >= 2, ..ButtonSpec::new(&compare, A_COMPARE, false) },
            ButtonSpec { enabled: has, ..ButtonSpec::new("Reuse seed", A_REUSE, false) },
            ButtonSpec::new("New seed", A_NEWSEED, false),
            ButtonSpec { enabled: !self.prompt.is_empty(), ..ButtonSpec::new("Copy words", A_COPY_PROMPT, false) },
        ];
        widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs.map(crate::labicons::wear)).bottom + gap
    }

    /// The two pictures side by side and the strip of the session: results, so they sit with the picture.
    pub(crate) fn draw_picture_gallery(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = y;
        if self.pair_pics.len() == 2 {
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Bold, "Side by side", 1) + m.gap(Space::Xs);
            let half = ((w - gap) / BOTH_SIDES).max(0.0);
            let h = m.leading(m.size(TypeRole::Large)) * PICTURE_ROWS / BOTH_SIDES;
            let mut bottom = y;
            for (k, &i) in self.pair_pics.iter().enumerate() {
                let Some(p) = self.history.get(i) else { continue };
                let x = k as f32 * (half + gap);
                let r = contain(Rect::new(x, y, half, h), p.view.width, p.view.height);
                c.image(r, &p.view);
                c.hit(r, Hit::new(0, format!("Compared picture {}: {} on {}", k + 1, p.model, p.provider), Role::Image));
                let cap = format!("{} on {} \u{b7} {}x{} \u{b7} seed {}", p.model, p.provider, p.size.0, p.size.1, p.seed);
                bottom = bottom.max(para(c, m, x, y + h + m.gap(Space::Xs), half, TypeRole::Small, th.muted, TextStyle::Regular, &cap, 2));
            }
            y = bottom + gap;
        }
        if self.history.len() > 1 {
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Bold, "Pictures of this session", 1) + m.gap(Space::Xs);
            let side = m.control_h() * THUMB_SIDE;
            let first = self.history.len().saturating_sub(MAX_THUMBS);
            let per = (((w + m.gap(Space::Xs)) / (side + m.gap(Space::Xs))) as usize).max(1);
            for (k, p) in self.history[first..].iter().enumerate() {
                let (col, row) = (k % per, k / per);
                let r = Rect::new(col as f32 * (side + m.gap(Space::Xs)), y + row as f32 * (side + m.gap(Space::Xs)), side, side);
                c.image(contain(r, p.view.width, p.view.height), &p.view);
                c.hit(r, Hit::new(A_THUMB + k as u32, format!("Show picture {}", first + k + 1), Role::Button));
            }
            let rows = self.history[first..].len().div_ceil(per);
            y += rows as f32 * (side + m.gap(Space::Xs)) + gap;
        }
        y
    }

    /// The Compare and Copy answer buttons.
    pub(crate) fn draw_vision_compare(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let compare = self.compare_label();
        let specs = [ButtonSpec { enabled: self.model_list().len() >= 2, ..ButtonSpec::new(&compare, A_COMPARE, false) }, ButtonSpec { enabled: self.answer.is_some(), ..ButtonSpec::new("Copy answer", A_COPY_ANSWER, false) }];
        widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs.map(crate::labicons::wear)).bottom + gap
    }

    /// The two answers side by side.
    pub(crate) fn draw_vision_pair(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = y;
        if self.pair_answers.len() == 2 {
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Bold, "Side by side", 1) + m.gap(Space::Xs);
            let half = ((w - gap) / BOTH_SIDES).max(0.0);
            let mut bottom = y;
            for (k, a) in self.pair_answers.iter().enumerate() {
                let x = k as f32 * (half + gap);
                let head = format!("{} on {}", a.model, a.provider);
                let mut cy = para(c, m, x, y, half, TypeRole::Small, th.accent, TextStyle::Bold, &head, 1);
                let lines = wrap(c, m.size(TypeRole::Body), TextStyle::Regular, &a.text, half).len();
                cy = para(c, m, x, cy, half, TypeRole::Body, th.text, TextStyle::Regular, &a.text, lines.max(1));
                bottom = bottom.max(cy);
            }
            y = bottom + gap;
        }
        y
    }

    /// The Copy and Clear buttons under the log.
    pub(crate) fn log_buttons(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let mut specs = vec![ButtonSpec::new("Copy log", A_COPY_LOG, false), ButtonSpec::new("Clear log", A_CLEAR_LOG, false)];
        if self.log.len() > LOG_LINES {
            specs.push(ButtonSpec { enabled: self.log_at + LOG_LINES < self.log.len(), ..ButtonSpec::new("Earlier lines", A_LOG_EARLIER, false) });
            specs.push(ButtonSpec { enabled: self.log_at > 0, ..ButtonSpec::new("Later lines", A_LOG_LATER, false) });
        }
        widgets::button_flow(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), w, 0.0), &specs.into_iter().map(crate::labicons::wear).collect::<Vec<_>>()).bottom
    }

    pub(crate) fn draw_video_controls(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, origin: (f32, f32)) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = para(c, m, 0.0, 0.0, w, TypeRole::Small, th.muted, TextStyle::Regular, &video_line(&self.cat), MESSAGE_LINES + 1) + gap;
        let model = self.vision_model();
        let name = model.as_ref().map_or("No model".to_string(), |x| x.short_name());
        let from = if self.video_path.is_empty() { "none yet".to_string() } else { self.video_path.clone() };
        y = para(c, m, 0.0, y, w, TypeRole::Body, th.text, TextStyle::Regular, &format!("Video: {from}"), 2) + m.gap(Space::Xs);
        let every = format!("Frames: {}", self.every().label());
        let pick = [ButtonSpec::new("Choose a video", A_VIDEO_FILE, false), ButtonSpec::new(&every, A_EVERY, false)];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &pick.map(crate::labicons::wear)).bottom + gap;
        y = self.draw_box(c, th, m, y, w, Focus::Question, origin);
        let quick: Vec<ButtonSpec> = QUICK.iter().enumerate().map(|(i, (n, _))| ButtonSpec::new(n, A_QUICK + i as u32, false)).collect();
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &quick).bottom + gap;
        let busy = self.busy.is_some();
        let model_label = format!("Model: {name}");
        let specs = [
            ButtonSpec { key_hint: Some("g"), enabled: !busy && model.is_some() && !self.video_path.is_empty(), ..ButtonSpec::new("Ask about the frames", A_GO, true) },
            ButtonSpec { key_hint: Some("Esc"), enabled: busy, ..ButtonSpec::new("Stop", A_STOP, false) },
            ButtonSpec { key_hint: Some("m"), enabled: model.is_some(), ..ButtonSpec::new(&model_label, A_MODEL, false) },
            ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Read model lists", A_REFRESH, false) },
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs.map(crate::labicons::wear)).bottom + gap;
        if let Some(t) = &self.busy {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.accent, TextStyle::Bold, t, MESSAGE_LINES) + gap;
        }
        y
    }

    /// The result side of the Video tab: the answer for each frame with its time.
    pub(crate) fn draw_video_media(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        let busy = self.busy.is_some();
        let top = y;
        if let Some(o) = &self.video_out {
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Bold, &format!("{} frames \u{b7} {} on {} \u{b7} {}", o.frames, o.model, o.provider, iyakki_ui_sdk::lab::ms_text(o.ms)), 2) + m.gap(Space::Xs);
            for (when, text) in &o.answers {
                let line = format!("{when}: {text}");
                let lines = wrap(c, m.size(TypeRole::Body), TextStyle::Regular, &line, w).len();
                y = para(c, m, 0.0, y, w, TypeRole::Body, th.text, TextStyle::Regular, &line, lines.max(1)) + m.gap(Space::Xs);
            }
            y += gap;
        } else if !busy {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.muted, TextStyle::Regular, "The answers will be here, one for each frame. Choose a video, type a question and press Ask about the frames.", MESSAGE_LINES) + gap;
        }
        if self.video_out.is_some() {
            c.hit(Rect::new(0.0, top, w, (y - top).max(m.min_target())), Hit::new(0, "Video answers", Role::Text));
        }
        y
    }

    // ---- the tools
    fn said(&self, none: &str) -> Result<String, String> {
        match &self.msg {
            Some((t, true)) => Ok(t.clone()),
            Some((e, false)) => Err(e.clone()),
            None => Err(none.to_string()),
        }
    }

    pub(crate) fn run_tool_more(&mut self, tool: &str, args: &Args) -> Result<String, String> {
        match tool {
            "lab_picture_source" => {
                if self.busy.is_some() {
                    return Err("A job runs now; wait for it or stop it.".into());
                }
                let src = args.str("source").map(str::trim).filter(|s| !s.is_empty()).ok_or("a source is needed: a file path, camera or clipboard")?.to_string();
                self.set_tab(1);
                self.msg = None;
                let clip = clip_arg(&src)?;
                let s = match src.to_lowercase().as_str() {
                    "camera" => Source::Camera,
                    "screen" if !self.screen_on => return Err(crate::SCREEN_PARKED_WORDS.into()),
                    "screen" => Source::Screen,
                    _ if clip.is_some() => {
                        self.clip_want = clip.flatten();
                        Source::Clipboard
                    }
                    _ => {
                        self.source = Some(Source::File(src.clone()));
                        return Ok(format!("The picture is the file {src}."));
                    }
                };
                if s == Source::Camera && !self.has_camera {
                    return Err(self.no_camera_words().into());
                }
                self.choose_source(s);
                Ok("The person is asked to allow it on the screen; then ask about the picture.".into())
            }
            "lab_compare_set" => {
                let kind = args.str("kind").map(|k| k.trim().to_lowercase()).unwrap_or_default();
                let want = args.str("model").map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()).ok_or("a model name is needed")?;
                let tab = match kind.as_str() {
                    "picture" => 0,
                    "vision" => 1,
                    _ => return Err("the kind is picture or vision".into()),
                };
                if self.tabs.selected() != tab {
                    self.set_tab(tab);
                }
                if want == "none" {
                    self.compare = None;
                    return Ok("Comparing is off.".into());
                }
                let list = self.model_list();
                let m = list.iter().find(|m| m.model.to_lowercase() == want).or_else(|| list.iter().find(|m| m.label().to_lowercase().contains(&want))).cloned();
                let Some(m) = m else { return Err(format!("no {kind} model matches `{want}`; the list: {}", list.iter().map(LabModel::label).collect::<Vec<_>>().join("; "))) };
                self.compare = Some((m.provider.clone(), m.model.clone()));
                Ok(format!("The next run is made with {} too.", m.label()))
            }
            "lab_video_ask" => {
                if self.busy.is_some() {
                    return Err("A job runs now; wait for it or stop it.".into());
                }
                let question = args.str("question").ok_or("a question is needed")?.to_string();
                let path = args.str("path").map(str::trim).filter(|p| !p.is_empty()).ok_or("the path of a video file is needed")?.to_string();
                if let Some(e) = args.str("every") {
                    let (kind, n) = e.split_once(':').ok_or("every is `frames:8` or `seconds:5`")?;
                    let n: u32 = n.trim().parse().map_err(|_| "every is `frames:8` or `seconds:5`".to_string())?;
                    let found = EVERY.iter().position(|x| match (x, kind.trim()) {
                        (Every::Frames(k), "frames") => *k == n,
                        (Every::Seconds(k), "seconds") => *k == n,
                        _ => false,
                    });
                    self.every_at = found.ok_or_else(|| format!("the choices are {}", EVERY.iter().map(|x| x.label()).collect::<Vec<_>>().join("; ")))?;
                }
                self.set_tab(2);
                self.video_path = path;
                self.question.set(&question);
                self.msg = None;
                self.go();
                if self.modal.is_some() {
                    return Ok("Video: the person is asked first (a yes is needed on the screen); nothing is sent before it.".into());
                }
                if self.busy.is_some() {
                    return Ok("Video: started. lab_status shows how it goes.".into());
                }
                match &self.msg {
                    Some((e, false)) => Err(e.clone()),
                    _ => Err("Video: nothing was started.".into()),
                }
            }
            "lab_seed" => match args.str("action").unwrap_or("") {
                "reuse" => {
                    self.reuse_seed();
                    self.said("Nothing changed.")
                }
                "new" => {
                    self.new_seed();
                    self.said("Nothing changed.")
                }
                _ => Err("the action is reuse or new".into()),
            },
            "lab_picture_show" => {
                let n = args.uint("n").ok_or("the number of the picture is needed")? as usize;
                if n == 0 || !self.show_picture(n - 1) {
                    return Err(format!("There is no picture {n}; this session has {}.", self.history.len()));
                }
                Ok(format!("Picture {n} of {} is on show.", self.history.len()))
            }
            "lab_copy" => {
                self.msg = None;
                self.copy(args.str("what").unwrap_or(""));
                self.said("Nothing was copied.")
            }
            "lab_log_clear" => {
                self.msg = None;
                self.clear_log();
                self.said("Nothing changed.")
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}

/// Lane labfix: the `source` of a Lab tool when it names the clipboard. `Ok(None)`: it does not; `Ok(Some(None))`: the clipboard, the person picks from the list;
/// `Ok(Some(Some(i)))`: `clipboard:N` (N from 1, the newest) as the index `i` of the list. A number that is not a positive whole number is refused in words.
pub(crate) fn clip_arg(src: &str) -> Result<Option<Option<usize>>, String> {
    let low = src.trim().to_lowercase();
    let Some(rest) = low.strip_prefix("clipboard") else { return Ok(None) };
    if rest.trim().is_empty() {
        return Ok(Some(None));
    }
    if !rest.starts_with([':', '#', ' ']) {
        return Ok(None);
    }
    let rest = rest.trim_start_matches([':', '#', ' ']);
    match rest.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(Some(Some(n - 1))),
        _ => Err("The clipboard picture is named by its number in the list: clipboard:1 is the newest.".into()),
    }
}
