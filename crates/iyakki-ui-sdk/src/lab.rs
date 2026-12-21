//! The LAB port: what an SDK app needs to make pictures with a model and to ask a vision model about a picture, and nothing else. The app never opens a file,
//! never reaches the camera or the screen and never calls a provider (the core rule): it is handed a [`LabPort`] and the port is the core's. The data types and the
//! rules (model lists, requests, the bounds of a size or a step count, the log lines) are the pure model crate's (`iyakki-lab-model`), re-exported here, so the SDK
//! app, the older LAB tile and the chat share them.
//!
//! One job runs at a time. The app hands the port a [`Job`] with [`LabPort::start`] and asks [`LabPort::poll`] on its heartbeat: `Running` with a progress line,
//! then once `PictureDone` or `VisionDone`. A picture comes back already decoded and made small enough to draw ([`VIEW_SIDE`] on its longest side, so it stays
//! under the SDK's one-megabyte limit for an image: as a JPEG view when it is larger than [`RGBA_SIDE`]); the port keeps the original bytes and the app saves a picture by its number ([`LabPort::save_picture`]).
//! A camera frame or a screenshot is private: the app asks the person first (a Material dialog) and the port records the use. A provider on another
//! computer is asked about the same way ([`LabPort::consent`] is the audit line); the port refuses to send to one the person has not agreed to this session.
//!
//! [`MemLab`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app and reads
//! every call (`calls()`); `set_down` makes every start refuse.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub use iyakki_lab_model::{bound_side, bound_steps, bytes_text, clean_text, fresh_seed, ms_text, parse_seed, video_line, Catalogue, ImageDefaults, Kind, LabModel, PictureRequest, Sees};
pub use iyakki_lab_model::{HISTORY_MAX_BYTES, HISTORY_MAX_ITEMS, MAX_SIDE, MAX_STEPS, MAX_TEXT, MIN_SIDE, MIN_STEPS};

use crate::canvas::{Image, ImageFormat};
use crate::files::{FilesPort, MemFiles};
use crate::voice::SharedFiles;

/// The longest side of a picture the port hands the app to draw. A picture of 1024 pixels is 4 MB as RGBA, which is over the SDK's one-megabyte limit for an
/// image (KI-1360); the limit is NOT raised (every list reader and every WASM guest would then have to accept four times the bytes from a core): the port hands
/// such a picture as a JPEG view (`ImageFormat::Jpeg`, quality lowered until it is under the limit) and a small one (up to [`RGBA_SIDE`]) as plain RGBA.
pub const VIEW_SIDE: u32 = 1024;
/// The longest side that still fits the image limit as RGBA (512 x 512 x 4 bytes). A port without a JPEG encoder (the in-memory fake) stays at this size.
pub const RGBA_SIDE: u32 = 512;

/// The size of the view of a `w` x `h` picture: the longest side at most `max`, the proportions kept, never larger than the picture, never zero.
pub fn view_size(w: u32, h: u32, max: u32) -> (u32, u32) {
    let longest = w.max(h);
    if longest <= max || longest == 0 {
        return (w.max(1), h.max(1));
    }
    (((w as u64 * max as u64) / longest as u64).max(1) as u32, ((h as u64 * max as u64) / longest as u64).max(1) as u32)
}

/// Where the picture a vision model is asked about comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A picture file the person may read (a path typed or pasted).
    File(String),
    /// One frame of the camera (private: the app asked first).
    Camera,
    /// The screen as it is now (private: the app asked first).
    Screen,
    /// The newest picture on the clipboard (private: the app asked first). The port refuses in words when there is none.
    Clipboard,
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::File(p) => format!("file {p}"),
            Source::Camera => "the camera".into(),
            Source::Screen => "the screen".into(),
            Source::Clipboard => "the clipboard".into(),
        }
    }
}

/// One picture of the clipboard history, as the list of the Clipboard source shows it (newest first). The history keeps no time of copying, so the row says the
/// place in the list, the size in pixels and the weight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipPicture {
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

impl ClipPicture {
    /// `Picture 2 · 800 x 600 · 1.4 MB`; the first is also `newest`.
    pub fn row(&self, index: usize) -> String {
        let kb = self.bytes as f64 / 1024.0;
        let weight = if kb >= 1024.0 { format!("{:.1} MB", kb / 1024.0) } else { format!("{} KB", kb.round().max(1.0) as u64) };
        format!("Picture {}{} \u{b7} {} x {} \u{b7} {}", index + 1, if index == 0 { " (newest)" } else { "" }, self.width, self.height, weight)
    }
}

/// One question about one picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisionJob {
    pub provider: String,
    pub model: String,
    pub question: String,
    pub source: Source,
}

/// The work the port runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Picture(PictureRequest),
    Vision(VisionJob),
}

/// A picture a model made.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureOut {
    /// The number [`LabPort::save_picture`] takes.
    pub id: u64,
    pub provider: String,
    pub model: String,
    pub remote: bool,
    pub prompt: String,
    pub negative: String,
    pub seed: u64,
    /// The size asked for and the size the picture really has.
    pub asked: (u32, u32),
    pub size: (u32, u32),
    pub steps: Option<u32>,
    pub ms: u64,
    /// What to draw: at most [`VIEW_SIDE`] on a side; RGBA up to [`RGBA_SIDE`], a JPEG view above it (always within the SDK's image limit).
    pub view: Image,
}

/// What a vision model answered.
#[derive(Clone, Debug, PartialEq)]
pub struct VisionOut {
    pub provider: String,
    pub model: String,
    pub remote: bool,
    pub text: String,
    /// `Sending 1024x768, 412 KB (was 4032x3024, 3.1 MB: made smaller)`: what went to the model.
    pub sent: String,
    pub tokens: Option<(u64, u64)>,
    pub ms: u64,
}

/// Where the running job is.
#[derive(Clone, Debug, PartialEq)]
pub enum Poll {
    /// Nothing runs.
    Idle,
    /// A job runs: the line to show.
    Running(String),
    /// The picture job ended (once): the picture, or why not.
    PictureDone(Result<PictureOut, String>),
    /// The vision job ended (once): the answer, or why not.
    VisionDone(Result<VisionOut, String>),
}

/// The sentences a port refuses the later additions with.
pub const NO_VIDEO_FRAMES: &str = "Taking frames from a video needs ffmpeg, which is installed on request; this screen cannot do it yet.";
pub const NO_COPY: &str = "This screen cannot copy to the clipboard yet.";
/// What the Clipboard source says when the history holds no picture (Lane labfix, owner 2026-12-17: it shows a list to pick from; an empty one says what to do).
pub const CLIPBOARD_EMPTY: &str = "The clipboard holds no picture. Copy a picture, then come back.";
pub const NO_CLIPBOARD_PICTURE: &str = "The clipboard holds no picture. Copy one first (in the browser, or a screenshot).";
pub const NO_LOG_CLEAR: &str = "This screen cannot clear the log.";
/// The most frames a video question takes.
pub const MAX_FRAMES: u32 = 12;

/// How the frames are chosen from a video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    /// This many frames, evenly spread.
    Frames(u32),
    /// One frame every this many seconds.
    Seconds(u32),
}

impl Every {
    pub fn label(self) -> String {
        match self {
            Every::Frames(n) => format!("{n} frames, evenly"),
            Every::Seconds(k) => format!("one frame every {k} s"),
        }
    }
}

/// One question about the frames of one video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoJob {
    pub provider: String,
    pub model: String,
    pub question: String,
    /// A video file the person may read.
    pub path: String,
    pub every: Every,
}

/// What a vision model answered about the frames of a video.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoOut {
    pub provider: String,
    pub model: String,
    pub remote: bool,
    /// How many frames were taken.
    pub frames: usize,
    /// One answer per frame: the time of the frame and what the model said.
    pub answers: Vec<(String, String)>,
    pub ms: u64,
}

/// Where the video job is.
#[derive(Clone, Debug, PartialEq)]
pub enum VideoPoll {
    Idle,
    Running(String),
    Done(Result<VideoOut, String>),
}

/// Why the Lab can or cannot use a camera (three different sentences, never one "no camera" for all of them; KI-37903).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraState {
    /// A camera is there and the person's account may use it.
    Ready,
    /// The core found no camera.
    NoCamera,
    /// The person's account has the camera switched off (the Camera app permission).
    NotAllowed,
}

/// What the LAB app asks of the rest of the system. Every call that sends something to a provider is the person's own act (the app asked first); an `Err`
/// is the sentence to show.
pub trait LabPort {
    /// The models of every enabled provider as the services know them (no network call).
    fn catalogue(&mut self) -> Catalogue;
    /// Is there a camera the person may use?
    fn has_camera(&mut self) -> bool;
    /// Why not, when there is no usable camera. A port that cannot tell says `NoCamera` for a missing camera.
    fn camera_state(&mut self) -> CameraState {
        if self.has_camera() { CameraState::Ready } else { CameraState::NoCamera }
    }
    /// The cameras of this computer by their listed names ("video0: HD 4MP WEBCAM"), for the choice when there are several. A port that cannot say gives none and
    /// the usual camera takes the still.
    fn cameras(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The person chose this camera (one of [`LabPort::cameras`]) for the next still; an empty name is the usual one.
    fn use_camera(&mut self, _name: &str) {}
    /// May this chat model take pictures in (asks the provider's list, nothing is sent).
    fn check_vision(&mut self, provider: &str, model: &str) -> Result<Sees, String>;
    /// The person agreed that pictures or questions may go to this provider on another computer, for this session (the audit line).
    fn consent(&mut self, provider: &str);
    /// Start a job; refused with a sentence when one runs already or the port may not.
    fn start(&mut self, job: Job) -> Result<(), String>;
    /// Where the job is; the end of a job is given once.
    fn poll(&mut self) -> Poll;
    /// Stop the job (a call already sent is not recalled: its answer is dropped).
    fn cancel(&mut self);
    /// Write picture `id` as a file in the person's Pictures folder, under their file rules: the sentence to show.
    fn save_picture(&mut self, id: u64) -> Result<String, String>;
    /// Read the providers' model lists again (Lemonade servers); the sentence to show.
    fn refresh_models(&mut self) -> Result<String, String>;
    /// The log of this session, one line per call, oldest first (what was asked of whom and what came of it).
    fn log(&mut self) -> Vec<String>;

    // ---- the later additions (F-SDK-1061, F-SDK-1062): each refuses by default, so an older port keeps working.
    /// Take frames from a video file and ask a vision model about each (one job at a time, like `start`). The port refuses when it cannot take frames.
    fn start_video(&mut self, _job: &VideoJob) -> Result<(), String> {
        Err(NO_VIDEO_FRAMES.into())
    }
    /// Where the video job is; the end is given once.
    fn poll_video(&mut self) -> VideoPoll {
        VideoPoll::Idle
    }
    /// Put text on the person's clipboard: the sentence to show.
    fn copy(&mut self, _text: &str) -> Result<String, String> {
        Err(NO_COPY.into())
    }
    /// Forget the session's log lines.
    fn clear_log(&mut self) -> Result<(), String> {
        Err(NO_LOG_CLEAR.into())
    }
    /// The words of the running vision job's answer that have arrived so far (F-SDK-3121); `None` when nothing has, or the port does not stream.
    fn partial_answer(&mut self) -> Option<String> {
        None
    }
    /// The pictures the clipboard history holds, newest first (F-LAB clipboard list). `None`: this port cannot list them (the Clipboard source then takes the newest
    /// one, as before). Only the sizes are given; the pixels stay with the port.
    fn clipboard_pictures(&mut self) -> Option<Vec<ClipPicture>> {
        None
    }
    /// The picture of the list (0 is the newest) the next question with the Clipboard source is about.
    fn use_clipboard(&mut self, _index: usize) {}
    /// The person's own files, for the Browse chooser of a picture or video file (`None`: this host has no file browser; the path is typed). Listing is the
    /// core's, under the person's file rules; the app only gets the path the person chose and never reads the file itself.
    fn files(&mut self) -> Option<&mut dyn FilesPort> {
        None
    }
}

/// A small picture of flat bands, for the in-memory port and the preview (RGBA, opaque).
pub fn sample_image(w: u32, h: u32, seq: u64, tint: u8) -> Image {
    let mut data = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let band = (x * 4 / w.max(1)) as u8;
            data.extend_from_slice(&[tint.wrapping_add(band * 40), (y * 255 / h.max(1)) as u8, 160u8.wrapping_sub(band * 30), 255]);
        }
    }
    Image { format: ImageFormat::Rgba, width: w, height: h, seq, data: Arc::new(data) }
}

#[derive(Default)]
struct Mem {
    no_files: bool,
    catalogue: Catalogue,
    camera: bool,
    camera_state: Option<CameraState>,
    cameras: Vec<String>,
    camera_name: String,
    camera_refused: Option<String>,
    stills: Vec<String>,
    calls: Vec<String>,
    job: Option<Job>,
    /// The polls that answer `Running` before the job ends.
    slow: u32,
    left: u32,
    picture_reply: Option<Result<(u32, u32), String>>,
    vision_reply: Option<Result<String, String>>,
    next_id: u64,
    saved: Vec<u64>,
    down: Option<String>,
    log: Vec<String>,
    vision_sees: Option<Result<Sees, String>>,
    clock: u64,
    video: Option<VideoJob>,
    video_reply: Option<Result<String, String>>,
    copied: Vec<String>,
    clipboard_picture: bool,
    /// The pictures of the pretend clipboard history (`None`: the port cannot list them).
    clip_list: Option<Vec<ClipPicture>>,
    clip_chosen: Option<usize>,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemLab(Rc<RefCell<Mem>>, SharedFiles);

fn model(provider: &str, kind: Kind, name: &str, remote: bool, sees: Sees, defaults: Option<(u32, u32, u32)>) -> LabModel {
    LabModel {
        provider: provider.into(),
        kind,
        model: name.into(),
        remote,
        place: if remote { "the internet" } else { "this computer" },
        size_gb: Some(6.9),
        defaults: defaults.map(|(w, h, s)| ImageDefaults { width: Some(w), height: Some(h), steps: Some(s) }),
        loaded: true,
        sees,
        why: "listed by the server".into(),
    }
}

impl MemLab {
    /// No models at all.
    pub fn empty() -> MemLab {
        MemLab(Rc::new(RefCell::new(Mem { next_id: 1, clock: 1_000, ..Mem::default() })), SharedFiles(Rc::new(RefCell::new(MemFiles::new()))))
    }

    /// Two picture models (one local, one on another computer), two vision models (one local) and one other chat model, a camera, and a picture reply.
    pub fn demo() -> MemLab {
        let m = MemLab::empty();
        {
            let mut s = m.0.borrow_mut();
            s.catalogue = Catalogue {
                pictures: vec![model("lemonade", Kind::Lemonade, "SD-Turbo", false, Sees::Unknown, Some((512, 512, 4))), model("cloud", Kind::OpenAi, "image-1", true, Sees::Unknown, None)],
                vision: vec![model("lemonade", Kind::Lemonade, "Qwen-VL", false, Sees::Yes, None), model("cloud", Kind::OpenAi, "gpt-vision", true, Sees::Yes, None)],
                chat_other: vec![model("lemonade", Kind::Lemonade, "Llama-3", false, Sees::Unknown, None)],
                video: vec![],
                pictures_not_downloaded: 1,
                vision_default: None,
            };
            s.camera = true;
            m.1 .0.borrow_mut().put("Pictures/chart.png", "png");
            m.1 .0.borrow_mut().put("Pictures/fox.jpg", "jpg");
            m.1 .0.borrow_mut().put("Videos/clip.mp4", "mp4");
            s.picture_reply = Some(Ok((32, 24)));
            s.vision_reply = Some(Ok("A red bar chart on a white page, four bars, the third is the highest.".into()));
        }
        m
    }

    // ---- what a test arranges
    /// A file on the made-up computer (a path of the person's home; the folders above it appear), for the Browse chooser.
    pub fn put_file(&self, path: &str, text: &str) {
        self.1 .0.borrow_mut().put(path, text);
    }
    /// The made-up computer has no file browser: Browse says so in words.
    pub fn set_no_files(&self) {
        self.0.borrow_mut().no_files = true;
    }
    pub fn set_catalogue(&self, c: Catalogue) {
        self.0.borrow_mut().catalogue = c;
    }
    /// The cameras this fake computer has (names as the camera service lists them); `set_camera(true)` alone is one camera without a name.
    pub fn set_cameras(&self, names: &[&str]) {
        let mut s = self.0.borrow_mut();
        s.cameras = names.iter().map(|n| n.to_string()).collect();
        s.camera = !names.is_empty();
    }
    /// The core refuses the camera at the moment of the still (the access card was refused, or the camera is busy) with this sentence.
    pub fn refuse_camera(&self, why: &str) {
        self.0.borrow_mut().camera_refused = Some(why.into());
    }
    /// The stills taken so far: the camera chosen for each (empty: the usual one). The pictures themselves are never kept here.
    pub fn camera_stills(&self) -> Vec<String> {
        self.0.borrow().stills.clone()
    }
    pub fn log_lines(&self) -> Vec<String> {
        self.0.borrow().log.clone()
    }
    /// How many pictures were saved to a file (a still from a camera is held in memory and never saved).
    pub fn files_written(&self) -> usize {
        self.0.borrow().saved.len()
    }

    /// The core says the camera is there but cannot be used for this reason (the permission is off).
    pub fn set_camera_state(&self, st: CameraState) {
        let mut s = self.0.borrow_mut();
        s.camera_state = Some(st);
        s.camera = st == CameraState::Ready;
    }

    pub fn set_camera(&self, on: bool) {
        self.0.borrow_mut().camera = on;
    }
    /// The picture the next picture job makes (its size), or why not.
    pub fn set_picture_reply(&self, r: Result<(u32, u32), String>) {
        self.0.borrow_mut().picture_reply = Some(r);
    }
    pub fn set_vision_reply(&self, r: Result<String, String>) {
        self.0.borrow_mut().vision_reply = Some(r);
    }
    /// What `check_vision` answers for every model (default: the catalogue's own word).
    pub fn set_vision_check(&self, r: Result<Sees, String>) {
        self.0.borrow_mut().vision_sees = Some(r);
    }
    /// A job answers `Running` this many polls before it ends.
    pub fn set_slow(&self, polls: u32) {
        self.0.borrow_mut().slow = polls;
    }
    /// Every start is refused with this sentence (`None`: works again).
    pub fn set_down(&self, why: Option<&str>) {
        self.0.borrow_mut().down = why.map(String::from);
    }

    // ---- what a test reads
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
    pub fn jobs_started(&self) -> usize {
        self.0.borrow().calls.iter().filter(|c| c.starts_with("start ")).count()
    }
    pub fn saved(&self) -> Vec<u64> {
        self.0.borrow().saved.clone()
    }
    /// What the next video job answers about each frame, or why not (default: a sentence).
    pub fn set_video_reply(&self, r: Result<String, String>) {
        self.0.borrow_mut().video_reply = Some(r);
    }
    /// Everything put on the clipboard, in order.
    /// Whether the pretend clipboard holds a picture.
    pub fn set_clipboard_picture(&self, on: bool) {
        self.0.borrow_mut().clipboard_picture = on;
    }
    /// The pictures the pretend clipboard history holds (width, height), newest first; the port then lists them.
    pub fn set_clipboard_pictures(&self, sizes: &[(u32, u32)]) {
        let mut s = self.0.borrow_mut();
        s.clip_list = Some(sizes.iter().map(|&(width, height)| ClipPicture { width, height, bytes: width as usize * height as usize * 4 }).collect());
        s.clipboard_picture = !sizes.is_empty();
    }
    /// The list place the last question with the Clipboard source was told to use.
    pub fn clipboard_chosen(&self) -> Option<usize> {
        self.0.borrow().clip_chosen
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }
}

impl LabPort for MemLab {
    fn catalogue(&mut self) -> Catalogue {
        let mut s = self.0.borrow_mut();
        s.calls.push("catalogue".into());
        s.catalogue.clone()
    }

    fn has_camera(&mut self) -> bool {
        self.0.borrow().camera
    }

    fn camera_state(&mut self) -> CameraState {
        let s = self.0.borrow();
        s.camera_state.unwrap_or(if s.camera { CameraState::Ready } else { CameraState::NoCamera })
    }

    fn cameras(&mut self) -> Vec<String> {
        self.0.borrow().cameras.clone()
    }

    fn use_camera(&mut self, name: &str) {
        self.0.borrow_mut().camera_name = name.into();
    }

    fn check_vision(&mut self, provider: &str, model: &str) -> Result<Sees, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(format!("check_vision {provider} {model}"));
        if let Some(r) = &s.vision_sees {
            return r.clone();
        }
        let all = s.catalogue.vision.iter().chain(s.catalogue.chat_other.iter());
        all.clone().find(|m| m.provider == provider && m.model == model).map(|m| m.sees).ok_or_else(|| format!("{model} is not in the list of {provider}."))
    }

    fn consent(&mut self, provider: &str) {
        self.0.borrow_mut().calls.push(format!("consent {provider}"));
    }

    fn clipboard_pictures(&mut self) -> Option<Vec<ClipPicture>> {
        self.0.borrow().clip_list.clone()
    }

    fn use_clipboard(&mut self, index: usize) {
        let mut s = self.0.borrow_mut();
        s.clip_chosen = Some(index);
        s.calls.push(format!("use_clipboard {index}"));
    }

    fn start(&mut self, job: Job) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        if let Some(d) = &s.down {
            return Err(d.clone());
        }
        if s.job.is_some() {
            return Err("A job is running already; wait for it or stop it.".into());
        }
        if let Job::Vision(VisionJob { source: Source::Clipboard, .. }) = &job {
            if !s.clipboard_picture {
                return Err(NO_CLIPBOARD_PICTURE.into());
            }
        }
        if let Job::Vision(VisionJob { source: Source::Camera, .. }) = &job {
            if let Some(why) = s.camera_refused.clone() {
                return Err(why);
            }
            let name = s.camera_name.clone();
            s.stills.push(name);
        }
        let what = match &job {
            Job::Picture(r) => format!("start picture {} on {} {}x{} seed {} steps {:?} negative {:?}: {}", r.model, r.provider, r.width, r.height, r.seed, r.steps, r.negative, r.prompt),
            Job::Vision(v) => format!("start vision {} on {} from {}: {}", v.model, v.provider, v.source.label(), v.question),
        };
        s.calls.push(what);
        s.left = s.slow;
        s.job = Some(job);
        Ok(())
    }

    fn poll(&mut self) -> Poll {
        let mut s = self.0.borrow_mut();
        let Some(job) = s.job.clone() else { return Poll::Idle };
        if s.left > 0 {
            s.left -= 1;
            return Poll::Running("Working\u{2026}".into());
        }
        s.job = None;
        s.clock += 1;
        match job {
            Job::Picture(r) => {
                let remote = s.catalogue.pictures.iter().any(|m| m.provider == r.provider && m.model == r.model && m.remote);
                let reply = s.picture_reply.clone().unwrap_or(Err("No reply was arranged.".into()));
                match reply {
                    Ok((w, h)) => {
                        let id = s.next_id;
                        s.next_id += 1;
                        let (vw, vh) = view_size(w, h, RGBA_SIDE);
                        s.log.push(format!("picture {} / {} {}x{} seed {}  HTTP 200  1.2 s", r.provider, r.model, r.width, r.height, r.seed));
                        Poll::PictureDone(Ok(PictureOut {
                            id,
                            provider: r.provider,
                            model: r.model,
                            remote,
                            prompt: r.prompt,
                            negative: r.negative.unwrap_or_default(),
                            seed: r.seed,
                            asked: (r.width, r.height),
                            size: (w, h),
                            steps: r.steps,
                            ms: 1200,
                            view: sample_image(vw, vh, id, (id as u8).wrapping_mul(37)),
                        }))
                    }
                    Err(e) => {
                        s.log.push(format!("picture {} / {}  ERROR: {e}", r.provider, r.model));
                        Poll::PictureDone(Err(e))
                    }
                }
            }
            Job::Vision(v) => {
                let remote = s.catalogue.vision.iter().chain(s.catalogue.chat_other.iter()).any(|m| m.provider == v.provider && m.model == v.model && m.remote);
                match s.vision_reply.clone().unwrap_or(Err("No reply was arranged.".into())) {
                    Ok(text) => {
                        let what = if v.source == Source::Camera { "camera, one still".to_string() } else { v.source.label() };
                        s.log.push(format!("vision {} / {}  {}  HTTP 200", v.provider, v.model, what));
                        Poll::VisionDone(Ok(VisionOut { provider: v.provider, model: v.model, remote, text, sent: format!("Sending 640x480, 38 KB from {}", v.source.label()), tokens: Some((120, 18)), ms: 900 }))
                    }
                    Err(e) => {
                        s.log.push(format!("vision {} / {}  ERROR: {e}", v.provider, v.model));
                        Poll::VisionDone(Err(e))
                    }
                }
            }
        }
    }

    fn cancel(&mut self) {
        let mut s = self.0.borrow_mut();
        s.calls.push("cancel".into());
        s.job = None;
        s.video = None;
    }

    fn save_picture(&mut self, id: u64) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(format!("save {id}"));
        if let Some(d) = &s.down {
            return Err(d.clone());
        }
        if id == 0 || id >= s.next_id {
            return Err("That picture is no longer kept; make it again.".into());
        }
        s.saved.push(id);
        Ok(format!("Saved as Pictures/lab-{id}.png"))
    }

    fn refresh_models(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push("refresh".into());
        Ok(format!("Read the model lists again: {} picture models.", s.catalogue.pictures.len()))
    }

    fn log(&mut self) -> Vec<String> {
        self.0.borrow().log.clone()
    }

    fn start_video(&mut self, job: &VideoJob) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        if let Some(d) = &s.down {
            return Err(d.clone());
        }
        if s.job.is_some() || s.video.is_some() {
            return Err("A job is running already; wait for it or stop it.".into());
        }
        if job.path.trim().is_empty() {
            return Err("Choose a video file first.".into());
        }
        s.calls.push(format!("start video {} on {} {} {:?}: {}", job.model, job.provider, job.path, job.every, job.question));
        s.left = s.slow;
        s.video = Some(job.clone());
        Ok(())
    }

    fn poll_video(&mut self) -> VideoPoll {
        let mut s = self.0.borrow_mut();
        let Some(job) = s.video.clone() else { return VideoPoll::Idle };
        if s.left > 0 {
            s.left -= 1;
            return VideoPoll::Running("Taking frames\u{2026}".into());
        }
        s.video = None;
        let remote = s.catalogue.vision.iter().chain(s.catalogue.chat_other.iter()).any(|m| m.provider == job.provider && m.model == job.model && m.remote);
        // the pretend video is thirty seconds long
        let n = match job.every {
            Every::Frames(n) => n,
            Every::Seconds(k) => 30 / k.max(1),
        }
        .clamp(1, MAX_FRAMES);
        let step = match job.every {
            Every::Seconds(k) => k.max(1),
            Every::Frames(_) => 30 / n,
        };
        match s.video_reply.clone().unwrap_or(Ok("Someone walks across the room.".into())) {
            Ok(text) => {
                s.log.push(format!("video {} / {}  {} frames  HTTP 200", job.provider, job.model, n));
                let answers = (0..n).map(|i| (format!("{} s", i * step), text.clone())).collect();
                VideoPoll::Done(Ok(VideoOut { provider: job.provider, model: job.model, remote, frames: n as usize, answers, ms: 2100 }))
            }
            Err(e) => {
                s.log.push(format!("video {} / {}  ERROR: {e}", job.provider, job.model));
                VideoPoll::Done(Err(e))
            }
        }
    }

    fn copy(&mut self, text: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.copied.push(text.to_string());
        Ok("Copied.".into())
    }

    fn clear_log(&mut self) -> Result<(), String> {
        self.0.borrow_mut().log.clear();
        Ok(())
    }

    fn partial_answer(&mut self) -> Option<String> {
        let s = self.0.borrow();
        if !matches!(s.job, Some(Job::Vision(_))) || s.left == 0 {
            return None;
        }
        let Some(Ok(text)) = &s.vision_reply else { return None };
        let cut = text.char_indices().nth(text.chars().count() / 2).map_or(text.len(), |(i, _)| i);
        Some(text[..cut].to_string()).filter(|t| !t.is_empty())
    }

    fn files(&mut self) -> Option<&mut dyn FilesPort> {
        if self.0.borrow().no_files {
            None
        } else {
            Some(&mut self.1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_job_runs_slowly_then_ends_once() {
        let mut m = MemLab::demo();
        m.set_slow(2);
        let r = PictureRequest { provider: "lemonade".into(), model: "SD-Turbo".into(), prompt: "a fox".into(), negative: None, width: 512, height: 512, steps: Some(4), seed: 7 };
        m.start(Job::Picture(r.clone())).unwrap();
        assert!(m.start(Job::Picture(r)).is_err(), "one job at a time");
        assert!(matches!(m.poll(), Poll::Running(_)) && matches!(m.poll(), Poll::Running(_)));
        let Poll::PictureDone(Ok(p)) = m.poll() else { panic!("the picture") };
        assert_eq!((p.id, p.remote, p.view.check().is_ok()), (1, false, true));
        assert_eq!(m.poll(), Poll::Idle, "the end is given once");
        assert!(m.save_picture(1).is_ok() && m.save_picture(9).is_err());
    }

    #[test]
    fn a_down_port_refuses_every_start() {
        let mut m = MemLab::demo();
        m.set_down(Some("The picture service is not ready."));
        assert_eq!(m.start(Job::Vision(VisionJob { provider: "lemonade".into(), model: "Qwen-VL".into(), question: "?".into(), source: Source::Camera })), Err("The picture service is not ready.".into()));
        assert_eq!(m.jobs_started(), 0);
    }

    #[test]
    fn a_video_job_takes_frames_answers_once_and_needs_a_file() {
        let mut m = MemLab::demo();
        let job = VideoJob { provider: "lemonade".into(), model: "Qwen-VL".into(), question: "What moves?".into(), path: "Videos/a.mp4".into(), every: Every::Seconds(10) };
        assert_eq!(m.start_video(&VideoJob { path: " ".into(), ..job.clone() }).unwrap_err(), "Choose a video file first.");
        m.set_slow(1);
        m.start_video(&job).unwrap();
        assert!(m.start_video(&job).is_err(), "one job at a time");
        assert!(matches!(m.poll_video(), VideoPoll::Running(_)));
        let VideoPoll::Done(Ok(o)) = m.poll_video() else { panic!("the answers") };
        assert_eq!((o.frames, o.answers.len(), o.answers[1].0.as_str(), o.remote), (3, 3, "10 s", false));
        assert_eq!(m.poll_video(), VideoPoll::Idle, "the end is given once");
        m.set_slow(0);
        m.set_video_reply(Err("The model took no video frames.".into()));
        m.start_video(&VideoJob { every: Every::Frames(50), ..job }).unwrap();
        assert_eq!(m.poll_video(), VideoPoll::Done(Err("The model took no video frames.".into())));
    }

    #[test]
    fn the_clipboard_source_needs_a_picture_and_the_words_so_far_show_while_a_question_runs() {
        let mut m = MemLab::demo();
        let job = |source| Job::Vision(VisionJob { provider: "lemonade".into(), model: "Qwen-VL".into(), question: "?".into(), source });
        assert_eq!(Source::Clipboard.label(), "the clipboard");
        assert_eq!(m.start(job(Source::Clipboard)), Err(NO_CLIPBOARD_PICTURE.into()));
        assert_eq!(m.jobs_started(), 0);
        m.set_clipboard_picture(true);
        m.set_vision_reply(Ok("A red square on a table.".into()));
        m.set_slow(2);
        assert_eq!(m.partial_answer(), None, "nothing runs yet");
        m.start(job(Source::Clipboard)).unwrap();
        assert_eq!(m.partial_answer().as_deref(), Some("A red square"));
        while matches!(m.poll(), Poll::Running(_)) {}
        assert_eq!(m.partial_answer(), None, "nothing is kept once the job ended");
    }

    #[test]
    fn copy_and_clear_log_work_on_the_memory_port_and_refuse_on_an_older_one() {
        let mut m = MemLab::demo();
        assert_eq!(m.copy("a fox").unwrap(), "Copied.");
        assert_eq!(m.copied(), ["a fox"]);
        m.clear_log().unwrap();
        struct Old;
        impl LabPort for Old {
            fn catalogue(&mut self) -> Catalogue {
                Catalogue::default()
            }
            fn has_camera(&mut self) -> bool {
                false
            }
            fn check_vision(&mut self, _: &str, _: &str) -> Result<Sees, String> {
                Ok(Sees::Yes)
            }
            fn consent(&mut self, _: &str) {}
            fn start(&mut self, _: Job) -> Result<(), String> {
                Ok(())
            }
            fn poll(&mut self) -> Poll {
                Poll::Idle
            }
            fn cancel(&mut self) {}
            fn save_picture(&mut self, _: u64) -> Result<String, String> {
                Ok(String::new())
            }
            fn refresh_models(&mut self) -> Result<String, String> {
                Ok(String::new())
            }
            fn log(&mut self) -> Vec<String> {
                Vec::new()
            }
        }
        let mut o = Old;
        assert_eq!(o.copy("x").unwrap_err(), NO_COPY);
        assert_eq!(o.clear_log().unwrap_err(), NO_LOG_CLEAR);
        let job = VideoJob { provider: "p".into(), model: "m".into(), question: "q".into(), path: "v".into(), every: Every::Frames(4) };
        assert_eq!(o.start_video(&job).unwrap_err(), NO_VIDEO_FRAMES);
        assert_eq!(o.poll_video(), VideoPoll::Idle);
        assert_eq!(Every::Frames(4).label(), "4 frames, evenly");
    }

    #[test]
    fn the_view_of_a_large_picture_keeps_its_proportions_and_the_longest_side_and_the_fake_stays_within_the_image_limit() {
        assert_eq!(VIEW_SIDE, 1024);
        assert_eq!(view_size(2048, 1024, VIEW_SIDE), (1024, 512));
        assert_eq!(view_size(1000, 3000, VIEW_SIDE), (341, 1024), "a tall picture is cut by its height, not its width");
        assert_eq!(view_size(640, 480, VIEW_SIDE), (640, 480), "never larger than the picture");
        assert_eq!(view_size(5000, 1, VIEW_SIDE), (1024, 1), "never zero");
        // 1024 x 1024 as RGBA is over the SDK limit (that is why a JPEG view exists); the fake stays at the RGBA side and passes the check
        assert!(1024 * 1024 * 4 > crate::canvas::MAX_IMAGE_BYTES);
        assert!(RGBA_SIDE as usize * RGBA_SIDE as usize * 4 <= crate::canvas::MAX_IMAGE_BYTES);
        let mut m = MemLab::demo();
        m.set_picture_reply(Ok((1024, 1024)));
        m.start(Job::Picture(PictureRequest { provider: "lemonade".into(), model: "SD-Turbo".into(), prompt: "a fox".into(), negative: None, width: 1024, height: 1024, steps: Some(4), seed: 7 })).unwrap();
        let Poll::PictureDone(Ok(p)) = m.poll() else { panic!("the picture") };
        assert_eq!(p.size, (1024, 1024));
        assert_eq!((p.view.width, p.view.height, p.view.format), (RGBA_SIDE, RGBA_SIDE, ImageFormat::Rgba));
        assert!(p.view.check().is_ok());
    }

    #[test]
    fn the_memory_port_offers_the_files_for_browse_and_an_older_port_or_a_host_without_a_browser_has_none() {
        let mut m = MemLab::demo();
        let l = m.files().expect("the demo has files").list("Pictures").unwrap();
        assert_eq!(l.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["chart.png", "fox.jpg"]);
        m.put_file("Pictures/extra.gif", "gif");
        assert_eq!(m.files().unwrap().list("Pictures").unwrap().entries.len(), 3);
        m.set_no_files();
        assert!(m.files().is_none());
    }
}
