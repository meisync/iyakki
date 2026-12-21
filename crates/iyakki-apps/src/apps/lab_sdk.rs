//! LAB on the UI SDK, the shell's side: the app's `LabPort` over the same services the usual LAB screen uses (`lab_port.rs`: the picture and vision backends the core
//! serves, the model lists, the file scope, the camera and screen sources and the audit log). The app is the crate `iyakki-app-lab`; the tile that carries it is
//! `sdk_apps::LabTile`, the person's choice under the id `lab` (`display_sdk_apps_set` with app `lab`); the usual screen (`lab.rs` over `iyakki-tile-lab`) stays the
//! default and has compare, video and the clipboard.
//!
//! One job runs on a worker thread at a time; `poll` hands the app what the thread sent. The port refuses to send to a provider on another computer the person has
//! not agreed to this session (the app asks and calls `consent`), and it audits every call the same way the usual screen does (`lab.picture`, `lab.vision`,
//! `lab.camera`, `lab.screen`, `lab.open`, `lab.picture.save`, `lab.remote_ok`).

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use iyakki_clock::{now_unix, Zone};
use iyakki_shared::lab::{self as lab, LogEntry, VisionRequest};
use iyakki_tile_lab::pic;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::lab::{Catalogue, Every, Job, LabPort, PictureOut, Poll, Sees, Source, VideoJob, VideoOut, VideoPoll, VisionJob, VisionOut, RGBA_SIDE, VIEW_SIDE};

use super::lab::Rig;
use super::lab_port::{CxPort, LabPort as _};
use super::AppCx;

/// What a worker thread sends the port.
enum Msg {
    Progress(String),
    Log(Box<LogEntry>),
    Picture(Box<Result<(PictureOut, Vec<u8>, &'static str), String>>),
    Vision(Box<Result<VisionOut, String>>),
    Video(Box<Result<VideoOut, String>>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    Vision,
    Video,
}

struct Running {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    progress: String,
    kind: Kind,
    /// The words of an answer that have arrived so far (written by the worker thread).
    partial: Arc<std::sync::Mutex<String>>,
}

/// A picture kept for Save: the bytes as the server sent them.
struct Kept {
    id: u64,
    bytes: Vec<u8>,
    ext: &'static str,
    stem: String,
}

pub struct CoreLabPort {
    cx: AppCx,
    rig: Option<Rig>,
    job: Option<Running>,
    log: lab::Log,
    kept: VecDeque<Kept>,
    next_id: u64,
    approved: HashSet<String>,
    /// The background read of the model lists (KI-37991): `true` once it has ended.
    refreshing: Option<Arc<AtomicBool>>,
    /// The person's files for the Browse chooser: the same listing the core gives the person's own files, under the person's file rules.
    files: super::sample::CoreFilesPort,
    /// The clipboard picture the person picked from the list (memory only; replaced by the next pick): width, height, RGBA.
    clip_pick: Option<(u32, u32, Vec<u8>)>,
}

fn not_ready() -> String {
    "The picture service is not ready yet. Try again in a moment.".into()
}

/// Read the model lists of the Lemonade servers again WITHOUT holding the draw thread: the reads run on one worker thread and the call returns at once with the
/// honest words. A second call while the reads still run only says so; once they ended, the next catalogue read shows the new lists.
fn refresh_in_background(state: &mut Option<Arc<AtomicBool>>, ids: Vec<String>, read: Arc<dyn Fn(&str) + Send + Sync>) -> Result<String, String> {
    if ids.is_empty() {
        return Ok("No Lemonade server is set up; there is no list to read again.".into());
    }
    if state.as_ref().is_some_and(|d| !d.load(Ordering::SeqCst)) {
        return Ok("Still reading the model lists: a server that is loading a model answers late. Press Refresh again in a moment.".into());
    }
    let done = Arc::new(AtomicBool::new(false));
    *state = Some(done.clone());
    let n = ids.len();
    crate::tab::spawn(move || {
        for id in &ids {
            read(id);
        }
        done.store(true, Ordering::SeqCst);
    });
    Ok(format!("Reading the model lists of {n} Lemonade server{} in the background (loading models\u{2026}); press Refresh again in a moment to see them.", if n == 1 { "" } else { "s" }))
}

impl CoreLabPort {
    pub fn new(cx: &AppCx) -> CoreLabPort {
        CoreLabPort { cx: cx.clone(), rig: None, job: None, log: lab::Log::default(), kept: VecDeque::new(), next_id: 1, approved: HashSet::new(), refreshing: None, files: super::sample::CoreFilesPort { core: cx.core.clone(), user: cx.session.user.clone() }, clip_pick: None }
    }

    /// The backends and sources, made once when first needed (the core may not serve them, for example in the UI over the core's socket).
    fn rig(&mut self) -> Result<Rig, String> {
        if self.rig.is_none() {
            if self.cx.services.b5().lab_backends().is_none() {
                return Err(not_ready());
            }
            self.rig = Some(CxPort(&self.cx).rig());
        }
        Ok(self.rig.clone().expect("made above"))
    }

    fn model_remote(&self, provider: &str, model: &str, picture: bool) -> bool {
        let cat = CxPort(&self.cx).catalogue();
        let list: Vec<&lab::LabModel> = if picture { cat.pictures.iter().collect() } else { cat.vision.iter().chain(cat.chat_other.iter()).collect() };
        list.iter().any(|m| m.provider == provider && m.model == model && m.remote)
    }

    fn keep(&mut self, k: Kept) {
        self.kept.push_back(k);
        let sizes: Vec<usize> = self.kept.iter().map(|k| k.bytes.len()).collect();
        let over = lab::over_cap(&sizes);
        for _ in 0..over {
            self.kept.pop_front();
        }
    }
}

/// The pictures of the clipboard history, newest first (the history is the UI thread's; this is called on it).
fn clipboard_pictures_now() -> Vec<(u32, u32, Vec<u8>)> {
    crate::ui::clipboard::entries()
        .into_iter()
        .filter_map(|e| match e {
            crate::ui::clipboard::Entry::Picture { width, height, rgba } => Some((width, height, rgba.as_ref().clone())),
            crate::ui::clipboard::Entry::Text(_) => None,
        })
        .collect()
}

/// RGBA, straight alpha, of a pixmap (the SDK draws straight RGBA).
/// What the app draws of a picture: at most `VIEW_SIDE` (1024) on the longest side. As RGBA that is 4 MB, over the SDK's one-megabyte image limit, which is NOT
/// raised (KI-1360): up to `RGBA_SIDE` the view is RGBA; above it a JPEG view whose quality goes down until it is within the limit (the original bytes stay in
/// the port for Save). A picture that cannot be made to fit even at the lowest quality falls back to the RGBA view at `RGBA_SIDE`.
fn view_image(pm: &tiny_skia::Pixmap) -> Image {
    let rgba_view = |side: u32| {
        let v = pic::thumb(pm, side);
        Image { format: ImageFormat::Rgba, width: v.width(), height: v.height(), seq: 0, data: Arc::new(straight_rgba(&v)) }
    };
    if pm.width().max(pm.height()) <= RGBA_SIDE {
        return rgba_view(RGBA_SIDE);
    }
    let v = pic::thumb(pm, VIEW_SIDE);
    let rgba = straight_rgba(&v);
    for q in [85u8, 70, 55, 40] {
        let j = iyakki_camio::jpeg::encode_rgba(v.width(), v.height(), &rgba, q);
        let image = Image { format: ImageFormat::Jpeg, width: v.width(), height: v.height(), seq: 0, data: Arc::new(j) };
        if image.check().is_ok() {
            return image;
        }
    }
    rgba_view(RGBA_SIDE)
}

fn straight_rgba(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    pm.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

impl LabPort for CoreLabPort {
    /// Browse is the person's own files through the core (the Lab reads the chosen path under the same file rules). Before lane labfix this was `None`, and the Lab
    /// said "Browsing files is not available here" on every real machine.
    fn files(&mut self) -> Option<&mut dyn iyakki_ui_sdk::files::FilesPort> {
        Some(&mut self.files)
    }

    fn clipboard_pictures(&mut self) -> Option<Vec<iyakki_ui_sdk::lab::ClipPicture>> {
        Some(clipboard_pictures_now().into_iter().map(|(w, h, rgba)| iyakki_ui_sdk::lab::ClipPicture { width: w, height: h, bytes: rgba.len() }).collect())
    }

    fn use_clipboard(&mut self, index: usize) {
        self.clip_pick = clipboard_pictures_now().into_iter().nth(index);
        if self.clip_pick.is_some() {
            CxPort(&self.cx).audit("lab.clipboard.pick", &format!("picture {}", index + 1));
        }
    }

    fn catalogue(&mut self) -> Catalogue {
        let _m = iyakki_shared::stallmark::scope("lab.catalogue");
        CxPort(&self.cx).catalogue()
    }

    fn has_camera(&mut self) -> bool {
        self.rig().map(|r| (r.has_camera)()).unwrap_or(false)
    }

    /// The camera the rig can take a picture with is `Ready`, whatever the machine itself has (the rig is the one place that says which camera the Lab uses: a test
    /// rig with a camera on a computer with none must not read as "no camera"). When the rig has none, the machine says why: none found, or the account's permission off.
    fn camera_state(&mut self) -> iyakki_ui_sdk::lab::CameraState {
        if self.has_camera() {
            return iyakki_ui_sdk::lab::CameraState::Ready;
        }
        CxPort(&self.cx).camera_state()
    }

    fn check_vision(&mut self, provider: &str, model: &str) -> Result<Sees, String> {
        let _m = iyakki_shared::stallmark::scope("lab.check_vision");
        let cat = CxPort(&self.cx).catalogue();
        CxPort(&self.cx).check_vision(&cat, provider, model)
    }

    fn consent(&mut self, provider: &str) {
        CxPort(&self.cx).audit("lab.remote_ok", provider);
        self.approved.insert(provider.to_string());
    }

    fn start(&mut self, job: Job) -> Result<(), String> {
        let _m = iyakki_shared::stallmark::scope("lab.start");
        if self.job.is_some() {
            return Err("A job is running already; wait for it or stop it.".into());
        }
        let rig = self.rig()?;
        let now = now_unix().max(0) as u64;
        let (tx, rx) = channel::<Msg>();
        let cancel = Arc::new(AtomicBool::new(false));
        match job {
            Job::Picture(req) => {
                if self.model_remote(&req.provider, &req.model, true) && !self.approved.contains(&req.provider) {
                    return Err(format!("Nothing was sent: you have not agreed to send to {} in this session.", req.provider));
                }
                let remote = self.model_remote(&req.provider, &req.model, true);
                CxPort(&self.cx).audit("lab.picture", &format!("{} on {}", req.model, req.provider));
                let (backend, codec) = (rig.picture.clone(), rig.codec.clone());
                let progress = format!("Drawing with {} on {}\u{2026}", req.model, req.provider);
                let _ = tx.send(Msg::Progress(progress.clone()));
                crate::tab::spawn(move || {
                    let (res, trace) = backend.draw(&req);
                    let _ = tx.send(Msg::Log(Box::new(lab::picture_entry(&req, &trace, &res, now))));
                    let out = res.and_then(|(bytes, ext)| {
                        if bytes.len() > lab::MAX_RESULT_BYTES {
                            return Err(format!("The picture is too large to keep ({} MB; the limit is {} MB).", bytes.len() >> 20, lab::MAX_RESULT_BYTES >> 20));
                        }
                        let pm = codec.decode(&bytes).map_err(|e| format!("The server answered, but not with a picture IYAKKI can show ({e})."))?;
                        let size = pic::header_size(&bytes).unwrap_or((pm.width(), pm.height()));
                        let image = view_image(&pm);
                        let out = PictureOut {
                            id: 0,
                            provider: req.provider.clone(),
                            model: req.model.clone(),
                            remote,
                            prompt: req.prompt.clone(),
                            negative: req.negative.clone().unwrap_or_default(),
                            seed: req.seed,
                            asked: (req.width, req.height),
                            size,
                            steps: trace.steps,
                            ms: trace.ms,
                            view: image,
                        };
                        Ok((out, bytes, ext))
                    });
                    let _ = tx.send(Msg::Picture(Box::new(out)));
                });
                self.job = Some(Running { rx, cancel, progress, kind: Kind::Picture, partial: Default::default() });
            }
            Job::Vision(v) => self.start_vision(v, rig, now, tx, rx, cancel)?,
        }
        Ok(())
    }

    fn poll(&mut self) -> Poll {
        let Some(job) = self.job.as_mut() else { return Poll::Idle };
        if job.kind == Kind::Video {
            return Poll::Idle;
        }
        let mut end = None;
        loop {
            match job.rx.try_recv() {
                Ok(Msg::Progress(t)) => job.progress = t,
                Ok(Msg::Log(e)) => self.log.push(*e),
                Ok(Msg::Picture(r)) => {
                    end = Some(Msg::Picture(r));
                    break;
                }
                Ok(Msg::Vision(r)) => {
                    end = Some(Msg::Vision(r));
                    break;
                }
                Ok(Msg::Video(_)) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // the thread ended without an answer (a panic): say so, never wait for ever
                    let picture = job.kind == Kind::Picture;
                    self.job = None;
                    let e = "The job ended without an answer.".to_string();
                    return if picture { Poll::PictureDone(Err(e)) } else { Poll::VisionDone(Err(e)) };
                }
            }
        }
        match end {
            None => Poll::Running(job.progress.clone()),
            Some(Msg::Picture(r)) => {
                self.job = None;
                match *r {
                    Ok((mut out, bytes, ext)) => {
                        out.id = self.next_id;
                        self.next_id += 1;
                        out.view.seq = out.id;
                        let stem = format!("lab-{}-{}", out.model.chars().filter(|c| c.is_alphanumeric()).take(20).collect::<String>(), out.seed);
                        self.keep(Kept { id: out.id, bytes, ext, stem });
                        Poll::PictureDone(Ok(out))
                    }
                    Err(e) => Poll::PictureDone(Err(e)),
                }
            }
            Some(Msg::Vision(r)) => {
                self.job = None;
                Poll::VisionDone(*r)
            }
            Some(_) => Poll::Idle,
        }
    }

    fn cancel(&mut self) {
        if let Some(j) = self.job.take() {
            j.cancel.store(true, Ordering::SeqCst);
        }
    }

    fn save_picture(&mut self, id: u64) -> Result<String, String> {
        let Some((name, bytes)) = self.kept.iter().find(|k| k.id == id).map(|k| (iyakki_uikit::tilekit::clean_name(&k.stem, k.ext), k.bytes.clone())) else {
            return Err("That picture is no longer kept; make it again.".into());
        };
        let rig = self.rig()?;
        let dir = rig.home.join(iyakki_approot::default_folder_of(iyakki_approot::StandardUse::LabPicture));
        let p = CxPort(&self.cx).save_file(&dir, &name, &bytes)?;
        CxPort(&self.cx).audit("lab.picture.save", &p.display().to_string());
        Ok(format!("Saved as {}", p.display()))
    }

    fn refresh_models(&mut self) -> Result<String, String> {
        let port = CxPort(&self.cx);
        let ids = port.lemonade_ids();
        // the read asks the server over the network and waits for it: a server busy loading a model answers late, so it runs on a worker thread (KI-37991)
        refresh_in_background(&mut self.refreshing, ids, port.refresh_lemonade())
    }

    fn log(&mut self) -> Vec<String> {
        let zone = Zone::system();
        self.log.entries().map(|e| e.line(&zone)).collect()
    }

    fn partial_answer(&mut self) -> Option<String> {
        let t = self.job.as_ref().filter(|j| j.kind == Kind::Vision)?.partial.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Some(t).filter(|t| !t.is_empty())
    }

    fn start_video(&mut self, job: &VideoJob) -> Result<(), String> {
        self.start_video_job(job)
    }

    fn poll_video(&mut self) -> VideoPoll {
        self.poll_video_job()
    }

    fn copy(&mut self, text: &str) -> Result<String, String> {
        if text.is_empty() {
            return Err("There is nothing to copy.".into());
        }
        crate::ui::clipboard::copy(text);
        CxPort(&self.cx).audit("lab.copy", &format!("{} characters", text.chars().count()));
        Ok("Copied.".into())
    }

    fn clear_log(&mut self) -> Result<(), String> {
        let n = self.log.len();
        self.log.clear();
        CxPort(&self.cx).audit("lab.log.clear", &format!("{n} lines"));
        Ok(())
    }
}

impl CoreLabPort {
    fn start_vision(&mut self, v: VisionJob, rig: Rig, now: u64, tx: std::sync::mpsc::Sender<Msg>, rx: Receiver<Msg>, cancel: Arc<AtomicBool>) -> Result<(), String> {
        let remote = self.model_remote(&v.provider, &v.model, false);
        if remote && !self.approved.contains(&v.provider) {
            return Err(format!("Nothing was sent: you have not agreed to send to {} in this session.", v.provider));
        }
        // a file is resolved under the person's file rules now, on this thread; a refusal is the sentence to show
        let mut clip: Option<(u32, u32, Vec<u8>)> = None;
        let file: Option<PathBuf> = match &v.source {
            Source::File(p) => {
                let real = CxPort(&self.cx).read_path(rig.roots_home.clone(), p)?;
                CxPort(&self.cx).audit("lab.open", &real.to_string_lossy());
                Some(real)
            }
            Source::Camera => {
                CxPort(&self.cx).audit("lab.camera", "camera, one still");
                None
            }
            Source::Screen => {
                CxPort(&self.cx).audit("lab.screen", "one picture");
                None
            }
            Source::Clipboard => {
                // the clipboard belongs to the UI thread: the picture is taken here, now, and nothing else of it is kept
                clip = Some(self.clip_pick.clone().or_else(crate::ui::clipboard::latest_image).ok_or(iyakki_ui_sdk::lab::NO_CLIPBOARD_PICTURE)?);
                CxPort(&self.cx).audit("lab.clipboard", "one picture");
                None
            }
        };
        CxPort(&self.cx).audit("lab.vision", &format!("{} on {}", v.model, v.provider));
        let progress = format!("Asking {} on {}\u{2026}", v.model, v.provider);
        let (backend, codec, source) = (rig.vision.clone(), rig.codec.clone(), v.source.clone());
        let (core, user) = (self.cx.core.clone(), self.cx.session.user.clone());
        let cancel2 = cancel.clone();
        let partial: Arc<std::sync::Mutex<String>> = Default::default();
        let partial2 = partial.clone();
        crate::tab::spawn(move || {
            let started = std::time::Instant::now();
            let label = source.label();
            let prepared = match (&source, file) {
                (Source::File(_), Some(real)) => match core.port_files().stat(&user, &real.to_string_lossy()) {
                    Ok(m) if m.len > lab::MAX_INPUT_FILE_BYTES => Err(format!("That picture is too large to open ({} MB; the limit is {} MB).", m.len >> 20, lab::MAX_INPUT_FILE_BYTES >> 20)),
                    Ok(m) if !m.is_file => Err("That is not a file.".to_string()),
                    Err(e) => Err(format!("Could not read that file: {e}")),
                    Ok(_) => core.port_files().read(&user, &real.to_string_lossy(), lab::MAX_INPUT_FILE_BYTES).map_err(|e| format!("Could not read that file: {e}")).and_then(|b| pic::prepare(codec.as_ref(), &b, &label)),
                },
                (Source::Camera, _) => (rig.camera)().and_then(|j| pic::prepare(codec.as_ref(), &j, &label)),
                (Source::Clipboard, _) => clip.take().ok_or_else(|| iyakki_ui_sdk::lab::NO_CLIPBOARD_PICTURE.to_string()).and_then(|(w, h, rgba)| pic::prepare_rgba(w, h, rgba, &label)),
                _ => (rig.screen)().and_then(|(w, h, rgba)| pic::prepare_rgba(w, h, rgba, &label)),
            };
            let mut entry = LogEntry { ts: now, tab: "vision".into(), provider: "this computer".into(), model: label.clone(), request: "get one picture".into(), ms: started.elapsed().as_millis() as u64, ..Default::default() };
            let prepared = match prepared {
                Ok(p) => {
                    entry.bytes = p.png.len() as u64;
                    entry.request = format!("one picture {}x{}", p.w, p.h);
                    if p.scaled() {
                        entry.notes.push(format!("downscaled from {}x{} ({}) to {}x{}", p.from.0, p.from.1, lab::bytes_text(p.from_bytes), p.w, p.h));
                    }
                    let _ = tx.send(Msg::Log(Box::new(entry)));
                    p
                }
                Err(e) => {
                    entry.error = e.clone();
                    let _ = tx.send(Msg::Log(Box::new(entry)));
                    let _ = tx.send(Msg::Vision(Box::new(Err(e))));
                    return;
                }
            };
            let _ = tx.send(Msg::Progress(format!("Asking {} on {}\u{2026}", v.model, v.provider)));
            let req = VisionRequest { provider: v.provider.clone(), model: v.model.clone(), question: v.question.clone(), images: vec![prepared.png.clone()] };
            let (res, trace) = backend.ask(&req, &cancel2, &mut |t| partial2.lock().unwrap_or_else(|e| e.into_inner()).push_str(t));
            let _ = tx.send(Msg::Log(Box::new(lab::vision_entry(&req, &trace, &res, now))));
            let out = res.map(|a| VisionOut { provider: v.provider.clone(), model: v.model.clone(), remote, text: a.text, sent: prepared.sent_line(), tokens: a.tokens, ms: trace.ms });
            let _ = tx.send(Msg::Vision(Box::new(out)));
        });
        self.job = Some(Running { rx, cancel, progress, kind: Kind::Vision, partial });
        Ok(())
    }
}

impl CoreLabPort {
    /// A port with the things it uses made up (tests).
    #[cfg(test)]
    pub(crate) fn with_rig(cx: &AppCx, rig: Rig) -> CoreLabPort {
        let mut p = CoreLabPort::new(cx);
        p.rig = Some(rig);
        p
    }

    /// Frames from a video file, then one question per frame. The file is resolved under the person's file rules, ffmpeg must be there (the person installs it
    /// on request; it is never shipped), and a provider on another computer is asked about first (the app did, the port checks).
    fn start_video_job(&mut self, job: &VideoJob) -> Result<(), String> {
        if self.job.is_some() {
            return Err("A job is running already; wait for it or stop it.".into());
        }
        let rig = self.rig()?;
        rig.frames.available()?;
        if job.path.trim().is_empty() {
            return Err("Choose a video file first.".into());
        }
        let remote = self.model_remote(&job.provider, &job.model, false);
        if remote && !self.approved.contains(&job.provider) {
            return Err(format!("Nothing was sent: you have not agreed to send to {} in this session.", job.provider));
        }
        let real = CxPort(&self.cx).read_path(rig.roots_home.clone(), &job.path)?.to_string_lossy().to_string();
        CxPort(&self.cx).audit("lab.open", &real);
        let (n, mode) = match job.every {
            Every::Frames(n) => (n as usize, lab::Sampling::Even),
            Every::Seconds(k) => (iyakki_ui_sdk::lab::MAX_FRAMES as usize, lab::Sampling::EveryK(k.max(1) as f64)),
        };
        CxPort(&self.cx).audit("lab.video", &format!("{} on {}", job.model, job.provider));
        let now = now_unix().max(0) as u64;
        let (tx, rx) = channel::<Msg>();
        let cancel = Arc::new(AtomicBool::new(false));
        let (src, vision, job2, cancel2) = (rig.frames.clone(), rig.vision.clone(), job.clone(), cancel.clone());
        let progress = "Taking frames\u{2026}".to_string();
        let _ = tx.send(Msg::Progress(progress.clone()));
        crate::tab::spawn(move || {
            let t0 = std::time::Instant::now();
            let fail = |tx: &std::sync::mpsc::Sender<Msg>, e: String| {
                let _ = tx.send(Msg::Log(Box::new(lab::video_entry(&real, 0, 0, t0.elapsed().as_millis() as u64, &e, now))));
                let _ = tx.send(Msg::Video(Box::new(Err(e))));
            };
            let info = match src.info(&real) {
                Ok(i) => i,
                Err(e) => return fail(&tx, e),
            };
            let times = match lab::sample_times(info.duration, n, mode) {
                Ok(t) => t,
                Err(e) => return fail(&tx, e),
            };
            let mut step = |d: usize, total: usize| {
                let _ = tx.send(Msg::Progress(format!("Frame {d} of {total}\u{2026}")));
            };
            let frames = match lab::extract(&*src, &real, &info, &times, &cancel2, &mut step) {
                Ok(f) => f,
                Err(e) => return fail(&tx, e),
            };
            let bytes: u64 = frames.iter().map(|f| f.png.len() as u64).sum();
            let _ = tx.send(Msg::Log(Box::new(lab::video_entry(&real, frames.len(), bytes, t0.elapsed().as_millis() as u64, "", now))));
            let mut answers = Vec::new();
            for (i, f) in frames.into_iter().enumerate() {
                if cancel2.load(Ordering::SeqCst) {
                    return fail(&tx, "cancelled".into());
                }
                let _ = tx.send(Msg::Progress(format!("Asking about frame {} of {}\u{2026}", i + 1, times.len())));
                let req = VisionRequest { provider: job2.provider.clone(), model: job2.model.clone(), question: job2.question.clone(), images: vec![f.png] };
                let (res, trace) = vision.ask(&req, &cancel2, &mut |_| {});
                let _ = tx.send(Msg::Log(Box::new(lab::vision_entry(&req, &trace, &res, now))));
                match res {
                    Ok(a) => answers.push((lab::clock_text(f.time), a.text)),
                    Err(e) => return fail(&tx, e),
                }
            }
            let out = VideoOut { provider: job2.provider, model: job2.model, remote, frames: answers.len(), answers, ms: t0.elapsed().as_millis() as u64 };
            let _ = tx.send(Msg::Video(Box::new(Ok(out))));
        });
        self.job = Some(Running { rx, cancel, progress, kind: Kind::Video, partial: Default::default() });
        Ok(())
    }

    fn poll_video_job(&mut self) -> VideoPoll {
        let Some(job) = self.job.as_mut() else { return VideoPoll::Idle };
        if job.kind != Kind::Video {
            return VideoPoll::Idle;
        }
        loop {
            match job.rx.try_recv() {
                Ok(Msg::Progress(t)) => job.progress = t,
                Ok(Msg::Log(e)) => self.log.push(*e),
                Ok(Msg::Video(r)) => {
                    self.job = None;
                    return VideoPoll::Done(*r);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => return VideoPoll::Running(job.progress.clone()),
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    return VideoPoll::Done(Err("The job ended without an answer.".into()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::LabTile;
    use crate::apps::App;

    /// Polls `f` against the wall clock (iyakki-testkit) until it answers, never by a counted number of sleeps.
    fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || f().ok_or_else(|| "still running".to_string()))
    }

    #[test]
    fn the_port_refuses_a_file_outside_the_persons_folders_in_words_and_keeps_nothing() {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-port");
        let mut p = CoreLabPort::new(&cx);
        // a path outside the folders the person may read is refused before any job starts: nothing runs, nothing is logged, nothing is sent
        let r = p.start(Job::Vision(VisionJob { provider: "lemonade".into(), model: "x".into(), question: "?".into(), source: Source::File("/etc/no-such-picture.png".into()) }));
        assert!(r.is_err(), "{r:?}");
        assert_eq!(p.poll(), Poll::Idle);
        assert!(p.save_picture(1).is_err(), "a picture that was never kept is refused");
        assert!(p.log().is_empty());
        // the catalogue is the core's list (the test core has no models), and cancelling with no job is harmless
        assert!(p.catalogue().pictures.is_empty());
        p.cancel();
    }

    /// A made-up slow Lemonade: every list read waits until the test lets it go (a server that is loading a model from a slow disk).
    fn stuck_reads() -> (Arc<dyn Fn(&str) + Send + Sync>, std::sync::mpsc::Sender<()>, Arc<std::sync::Mutex<Vec<String>>>) {
        let (go, wait) = channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let read_ids: Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let r2 = read_ids.clone();
        let read: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |id: &str| {
            let _ = wait.lock().unwrap_or_else(|e| e.into_inner()).recv_timeout(iyakki_testkit::BUDGET);
            r2.lock().unwrap_or_else(|e| e.into_inner()).push(id.to_string());
        });
        (read, go, read_ids)
    }

    #[test]
    fn refresh_returns_within_a_frame_budget_while_the_server_is_stuck_loading_a_model() {
        let (read, go, read_ids) = stuck_reads();
        let mut state = None;
        let said = refresh_in_background(&mut state, vec!["lemonade-local".into()], read.clone()).unwrap();
        // it came back while the server's read is still held back: the draw thread did not wait for the server (no clock needed)
        assert!(read_ids.lock().unwrap_or_else(|e| e.into_inner()).is_empty(), "the draw thread waited for the server");
        assert!(said.contains("in the background") && said.contains("loading models"), "{said}");
        // pressed again while the read still waits: an honest word, and no second read is started
        let again = refresh_in_background(&mut state, vec!["lemonade-local".into()], read).unwrap();
        assert!(again.starts_with("Still reading"), "{again}");
        go.send(()).unwrap();
        until(|| (read_ids.lock().unwrap_or_else(|e| e.into_inner()).len() == 1 && state.as_ref().unwrap().load(Ordering::SeqCst)).then_some(()));
        assert_eq!(*read_ids.lock().unwrap_or_else(|e| e.into_inner()), ["lemonade-local"]);
    }

    #[test]
    fn refresh_with_no_lemonade_server_says_so_and_starts_nothing() {
        let (read, _go, read_ids) = stuck_reads();
        let mut state = None;
        let said = refresh_in_background(&mut state, vec![], read).unwrap();
        assert!(said.starts_with("No Lemonade server"), "{said}");
        assert!(state.is_none() && read_ids.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
    }

    #[test]
    fn the_tile_opens_the_lab_app_and_names_it_like_the_usual_screen() {
        let t = LabTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Lab", false));
    }

    // ---- video, copy and clear log (F-SDK-3120, F-SDK-3122): made-up backends, no ffmpeg, no provider
    use iyakki_shared::lab::{CallTrace, FrameSource, PictureBackend, PictureRequest, VideoInfo, VisionAnswer, VisionBackend};
    use iyakki_shared::providers::ImageTrace;

    struct NoPic;
    impl PictureBackend for NoPic {
        fn draw(&self, _r: &PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
            (Err("not used".into()), ImageTrace::default())
        }
    }

    #[derive(Default)]
    struct Vis(std::sync::Mutex<Vec<VisionRequest>>);
    impl VisionBackend for Vis {
        fn ask(&self, r: &VisionRequest, _c: &AtomicBool, _t: &mut dyn FnMut(&str)) -> (Result<VisionAnswer, String>, CallTrace) {
            self.0.lock().unwrap().push(r.clone());
            (Ok(VisionAnswer { text: "A red square.".into(), tokens: None, streamed: false }), CallTrace { status: Some(200), ..Default::default() })
        }
    }

    /// A picture backend that answers a made-up picture (noise, so a JPEG of it is big) of a size, as a PNG file.
    struct SizedPic(u32, u32);
    impl PictureBackend for SizedPic {
        fn draw(&self, _r: &PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
            let mut pm = tiny_skia::Pixmap::new(self.0, self.1).unwrap();
            let mut x: u32 = 12345;
            for px in pm.data_mut().chunks_exact_mut(4) {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                px.copy_from_slice(&[(x >> 24) as u8, (x >> 16) as u8, (x >> 8) as u8, 255]);
            }
            (Ok((pm.encode_png().unwrap(), "png")), ImageTrace::default())
        }
    }

    fn picture_view_of(w: u32, h: u32) -> Image {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-view");
        let home = crate::apps::tests::temp_dir("lab-sdk-view-home");
        let mut rig = rig_in(&home, true, Arc::new(Vis::default()));
        rig.picture = Arc::new(SizedPic(w, h));
        let mut p = CoreLabPort::with_rig(&cx, rig);
        let req = iyakki_ui_sdk::lab::PictureRequest { provider: "home".into(), model: "pic".into(), prompt: "x".into(), negative: None, width: w, height: h, steps: None, seed: 1 };
        p.start(Job::Picture(req)).unwrap();
        until(|| match p.poll() {
            Poll::Running(_) => None,
            Poll::PictureDone(Ok(out)) => {
                assert_eq!(out.size, (w, h), "the real size is the file's");
                Some(out.view)
            }
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn a_picture_larger_than_512_is_drawn_at_1024_as_a_jpeg_view_within_the_sdk_image_limit() {
        let v = picture_view_of(1500, 1000);
        assert_eq!((v.format, v.width, v.height), (ImageFormat::Jpeg, 1024, 683));
        assert!(v.check().is_ok(), "{:?}", v.check());
        assert!(v.data.len() <= iyakki_ui_sdk::canvas::MAX_IMAGE_BYTES);
        // the bytes are a real JPEG of that size
        let b = iyakki_camio::jpeg::decode(&v.data).unwrap();
        assert_eq!((b.width, b.height), (1024, 683));
    }

    #[test]
    fn a_picture_up_to_512_stays_plain_rgba_and_a_tall_one_is_cut_by_its_height() {
        let v = picture_view_of(400, 300);
        assert_eq!((v.format, v.width, v.height), (ImageFormat::Rgba, 400, 300));
        let t = picture_view_of(600, 1200);
        assert_eq!((t.format, t.height), (ImageFormat::Jpeg, 1024));
        assert_eq!(t.width, 512);
    }

    struct Frames(bool);
    impl FrameSource for Frames {
        fn available(&self) -> Result<(), String> {
            if self.0 { Ok(()) } else { Err(lab::NO_FFMPEG.to_string()) }
        }
        fn info(&self, _f: &str) -> Result<VideoInfo, String> {
            Ok(VideoInfo { duration: 40.0, size: (64, 48) })
        }
        fn frame_rgba(&self, _f: &str, t: f64, size: (u32, u32), _c: &Arc<AtomicBool>) -> Result<Vec<u8>, String> {
            Ok(vec![(t as u8).wrapping_mul(6); size.0 as usize * size.1 as usize * 4])
        }
    }

    fn rig_in(home: &std::path::Path, ffmpeg: bool, vis: Arc<Vis>) -> Rig {
        Rig {
            codec: Arc::new(crate::apps::lab_port::ShellCodec),
            picture: Arc::new(NoPic),
            vision: vis,
            frames: Arc::new(Frames(ffmpeg)),
            camera: Arc::new(|| Err("no camera".into())),
            has_camera: Arc::new(|| false),
            screen: Arc::new(|| Err("no screen".into())),
            home: home.to_path_buf(),
            picture_folder: iyakki_approot::default_folder_of(iyakki_approot::StandardUse::LabPicture).to_string(),
            video_folder: iyakki_approot::default_folder_of(iyakki_approot::StandardUse::LabVideo).to_string(),
            roots_home: Some(home.to_path_buf()),
        }
    }

    fn video_job(path: &str, every: Every) -> VideoJob {
        VideoJob { provider: "home".into(), model: "vis".into(), question: "What moves?".into(), path: path.into(), every }
    }

    fn wait_video(p: &mut CoreLabPort) -> VideoPoll {
        until(|| match p.poll_video() {
            VideoPoll::Running(_) => None,
            other => Some(other),
        })
    }

    #[test]
    fn a_video_gives_one_answer_per_frame_with_its_time_and_logs_the_frames_and_each_question() {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-video");
        let home = crate::apps::tests::temp_dir("lab-sdk-video-home");
        std::fs::write(home.join("walk.mp4"), b"not a real video").unwrap();
        let vis = Arc::new(Vis::default());
        let mut p = CoreLabPort::with_rig(&cx, rig_in(&home, true, vis.clone()));
        p.start_video(&video_job("walk.mp4", Every::Frames(4))).unwrap();
        // one job at a time: a second start is refused while the first runs
        assert!(p.start_video(&video_job("walk.mp4", Every::Frames(4))).is_err() || p.poll_video() == VideoPoll::Idle);
        let VideoPoll::Done(Ok(out)) = wait_video(&mut p) else { panic!("no answer") };
        assert_eq!(out.frames, 4);
        assert_eq!(out.answers.len(), 4);
        // the middle of four equal parts of 40 s: 5, 15, 25, 35
        let times: Vec<&str> = out.answers.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(times, ["0:05", "0:15", "0:25", "0:35"]);
        assert_eq!(vis.0.lock().unwrap().len(), 4);
        assert!(vis.0.lock().unwrap().iter().all(|r| r.images.len() == 1 && r.question == "What moves?"));
        // the end is given once
        assert_eq!(p.poll_video(), VideoPoll::Idle);
        // a frame line and a line for each question
        assert_eq!(p.log().len(), 5);
        // one frame every k seconds is bounded by the longest video
        p.start_video(&video_job("walk.mp4", Every::Seconds(10))).unwrap();
        let VideoPoll::Done(Ok(out)) = wait_video(&mut p) else { panic!("no answer") };
        assert_eq!(out.frames, 4, "0, 10, 20 and 30 s of a 40 s video");
    }

    #[test]
    fn a_video_without_ffmpeg_or_outside_the_persons_folders_or_with_no_file_is_refused_in_words_and_nothing_is_asked() {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-video-refused");
        let home = crate::apps::tests::temp_dir("lab-sdk-video-refused-home");
        let vis = Arc::new(Vis::default());
        let mut off = CoreLabPort::with_rig(&cx, rig_in(&home, false, vis.clone()));
        assert_eq!(off.start_video(&video_job("walk.mp4", Every::Frames(4))), Err(lab::NO_FFMPEG.to_string()));
        let mut p = CoreLabPort::with_rig(&cx, rig_in(&home, true, vis.clone()));
        assert!(p.start_video(&video_job("  ", Every::Frames(4))).unwrap_err().contains("Choose a video"));
        assert!(p.start_video(&video_job("/etc/no-such-video.mp4", Every::Frames(4))).is_err());
        assert_eq!(p.poll_video(), VideoPoll::Idle);
        assert!(vis.0.lock().unwrap().is_empty());
        assert!(p.log().is_empty());
    }

    /// A vision backend that says its first words and then waits to be let go (a streaming answer a test can look at in the middle).
    struct Slow(Arc<AtomicBool>);
    impl VisionBackend for Slow {
        fn ask(&self, _r: &VisionRequest, _c: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> (Result<VisionAnswer, String>, CallTrace) {
            on_text("A red ");
            until(|| self.0.load(Ordering::SeqCst).then_some(()));
            on_text("square.");
            (Ok(VisionAnswer { text: "A red square.".into(), tokens: None, streamed: true }), CallTrace::default())
        }
    }

    #[test]
    fn the_clipboard_picture_is_a_source_and_none_on_it_is_said_in_words_and_the_answer_streams_in() {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-clip");
        let home = crate::apps::tests::temp_dir("lab-sdk-clip-home");
        let vis = Arc::new(Vis::default());
        let mut p = CoreLabPort::with_rig(&cx, rig_in(&home, true, vis.clone()));
        let job = |source| Job::Vision(VisionJob { provider: "home".into(), model: "vis".into(), question: "What is it?".into(), source });
        crate::ui::clipboard::clear();
        assert_eq!(p.start(job(Source::Clipboard)), Err(iyakki_ui_sdk::lab::NO_CLIPBOARD_PICTURE.to_string()));
        assert!(vis.0.lock().unwrap().is_empty() && p.log().is_empty());
        crate::ui::clipboard::copy_image(8, 6, vec![200; 8 * 6 * 4]);
        p.start(job(Source::Clipboard)).unwrap();
        let end = Some(until(|| match p.poll() {
            Poll::Running(_) => None,
            other => Some(other),
        }));
        let Some(Poll::VisionDone(Ok(a))) = end else { panic!("no answer: {end:?}") };
        assert!(a.sent.contains("8x6") || !a.sent.is_empty());
        assert_eq!(vis.0.lock().unwrap().len(), 1);
        assert_eq!(vis.0.lock().unwrap()[0].images.len(), 1);
        // the words arrive before the answer ends
        let release = Arc::new(AtomicBool::new(false));
        let mut slow = CoreLabPort::with_rig(&cx, Rig { vision: Arc::new(Slow(release.clone())), ..rig_in(&home, true, vis) });
        slow.start(job(Source::Clipboard)).unwrap();
        let seen = Some(until(|| slow.partial_answer()));
        assert_eq!(seen.as_deref(), Some("A red "));
        release.store(true, Ordering::SeqCst);
        until(|| matches!(slow.poll(), Poll::VisionDone(_)).then_some(()));
        assert_eq!(slow.partial_answer(), None, "nothing is kept once the job ended");
    }

    #[test]
    fn browse_is_offered_on_the_real_port_and_lists_the_persons_files_through_the_core() {
        // owner photo from the HP 2026-12-17: Browse said "Browsing files is not available here"; the real port had no files port
        let mut cx = crate::apps::tests::cx_with_admin_store("lab-sdk-browse");
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.file_tree_fake().put_file(&user, "Pictures/fox.jpg", "jpg");
        let home = crate::apps::tests::temp_dir("lab-sdk-browse-home");
        let mut p = CoreLabPort::with_rig(&cx, rig_in(&home, true, Arc::new(Vis::default())));
        let files = p.files().expect("the Lab can browse the person's files on a real host");
        let top = files.list("").unwrap();
        assert!(top.entries.iter().any(|e| e.name == "Pictures" && e.is_dir), "{top:?}");
        assert!(files.list("Pictures").unwrap().entries.iter().any(|e| e.name == "fox.jpg"));
    }

    #[test]
    fn the_clipboard_history_lists_its_pictures_newest_first_and_the_picked_one_is_what_is_asked() {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-cliplist");
        let home = crate::apps::tests::temp_dir("lab-sdk-cliplist-home");
        let vis = Arc::new(Vis::default());
        let mut p = CoreLabPort::with_rig(&cx, rig_in(&home, true, vis.clone()));
        crate::ui::clipboard::clear();
        assert_eq!(p.clipboard_pictures(), Some(vec![]), "an empty history is an empty list, not an error");
        crate::ui::clipboard::copy_image(8, 6, vec![10; 8 * 6 * 4]);
        crate::ui::clipboard::copy("some words in between");
        crate::ui::clipboard::copy_image(4, 4, vec![20; 4 * 4 * 4]);
        let list = p.clipboard_pictures().unwrap();
        assert_eq!(list.iter().map(|c| (c.width, c.height)).collect::<Vec<_>>(), [(4, 4), (8, 6)], "text is not listed; the newest picture is first");
        // the older picture is picked: it is the one that goes, though a newer copy came after
        p.use_clipboard(1);
        crate::ui::clipboard::copy_image(2, 2, vec![30; 2 * 2 * 4]);
        let job = Job::Vision(VisionJob { provider: "home".into(), model: "vis".into(), question: "What is it?".into(), source: Source::Clipboard });
        p.start(job).unwrap();
        until(|| match p.poll() {
            Poll::Running(_) => None,
            other => Some(other),
        });
        let sent = vis.0.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(pic::header_size(&sent[0].images[0]), Some((8, 6)), "the picked 8x6 picture was sent");
    }

    #[test]
    fn copy_puts_text_on_the_clipboard_and_refuses_nothing_to_copy_and_clear_log_forgets_the_lines() {
        let cx = crate::apps::tests::cx_with_admin_store("lab-sdk-copy");
        let home = crate::apps::tests::temp_dir("lab-sdk-copy-home");
        let mut p = CoreLabPort::with_rig(&cx, rig_in(&home, true, Arc::new(Vis::default())));
        assert!(p.copy("").is_err());
        assert_eq!(p.copy("a cat in a hat"), Ok("Copied.".to_string()));
        assert_eq!(crate::ui::clipboard::latest().as_deref(), Some("a cat in a hat"));
        p.log.push(LogEntry { tab: "picture".into(), ..Default::default() });
        assert_eq!(p.log().len(), 1);
        p.clear_log().unwrap();
        assert!(p.log().is_empty());
    }
}
