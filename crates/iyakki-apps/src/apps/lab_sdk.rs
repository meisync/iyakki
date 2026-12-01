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
use iyakki_ui_sdk::lab::{Catalogue, Job, LabPort, PictureOut, Poll, Sees, Source, VisionJob, VisionOut, VIEW_SIDE};

use super::lab::Rig;
use super::lab_port::{CxPort, LabPort as _};
use super::AppCx;

/// What a worker thread sends the port.
enum Msg {
    Progress(String),
    Log(Box<LogEntry>),
    Picture(Box<Result<(PictureOut, Vec<u8>, &'static str), String>>),
    Vision(Box<Result<VisionOut, String>>),
}

struct Running {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    progress: String,
    picture: bool,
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
}

fn not_ready() -> String {
    "The picture service is not ready yet. Try again in a moment.".into()
}

impl CoreLabPort {
    pub fn new(cx: &AppCx) -> CoreLabPort {
        CoreLabPort { cx: cx.clone(), rig: None, job: None, log: lab::Log::default(), kept: VecDeque::new(), next_id: 1, approved: HashSet::new() }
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

/// RGBA, straight alpha, of a pixmap (the SDK draws straight RGBA).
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
    fn catalogue(&mut self) -> Catalogue {
        CxPort(&self.cx).catalogue()
    }

    fn has_camera(&mut self) -> bool {
        self.rig().map(|r| (r.has_camera)()).unwrap_or(false)
    }

    fn check_vision(&mut self, provider: &str, model: &str) -> Result<Sees, String> {
        let cat = CxPort(&self.cx).catalogue();
        CxPort(&self.cx).check_vision(&cat, provider, model)
    }

    fn consent(&mut self, provider: &str) {
        CxPort(&self.cx).audit("lab.remote_ok", provider);
        self.approved.insert(provider.to_string());
    }

    fn start(&mut self, job: Job) -> Result<(), String> {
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
                        let view = pic::thumb(&pm, VIEW_SIDE);
                        let image = Image { format: ImageFormat::Rgba, width: view.width(), height: view.height(), seq: 0, data: Arc::new(straight_rgba(&view)) };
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
                self.job = Some(Running { rx, cancel, progress, picture: true });
            }
            Job::Vision(v) => self.start_vision(v, rig, now, tx, rx, cancel)?,
        }
        Ok(())
    }

    fn poll(&mut self) -> Poll {
        let Some(job) = self.job.as_mut() else { return Poll::Idle };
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
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // the thread ended without an answer (a panic): say so, never wait for ever
                    let picture = job.picture;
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
        let dir = rig.home.join("Pictures");
        let p = CxPort(&self.cx).save_file(&dir, &name, &bytes)?;
        CxPort(&self.cx).audit("lab.picture.save", &p.display().to_string());
        Ok(format!("Saved as {}", p.display()))
    }

    fn refresh_models(&mut self) -> Result<String, String> {
        let port = CxPort(&self.cx);
        let ids = port.lemonade_ids();
        if ids.is_empty() {
            return Ok("No Lemonade server is set up; there is no list to read again.".into());
        }
        let read = port.refresh_lemonade();
        for id in &ids {
            read(id);
        }
        Ok(format!("Read the model lists of {} Lemonade server{} again.", ids.len(), if ids.len() == 1 { "" } else { "s" }))
    }

    fn log(&mut self) -> Vec<String> {
        let zone = Zone::system();
        self.log.entries().map(|e| e.line(&zone)).collect()
    }
}

impl CoreLabPort {
    fn start_vision(&mut self, v: VisionJob, rig: Rig, now: u64, tx: std::sync::mpsc::Sender<Msg>, rx: Receiver<Msg>, cancel: Arc<AtomicBool>) -> Result<(), String> {
        let remote = self.model_remote(&v.provider, &v.model, false);
        if remote && !self.approved.contains(&v.provider) {
            return Err(format!("Nothing was sent: you have not agreed to send to {} in this session.", v.provider));
        }
        // a file is resolved under the person's file rules now, on this thread; a refusal is the sentence to show
        let file: Option<PathBuf> = match &v.source {
            Source::File(p) => {
                let real = CxPort(&self.cx).read_path(rig.roots_home.clone(), p)?;
                CxPort(&self.cx).audit("lab.open", &real.to_string_lossy());
                Some(real)
            }
            Source::Camera => {
                CxPort(&self.cx).audit("lab.camera", "one picture");
                None
            }
            Source::Screen => {
                CxPort(&self.cx).audit("lab.screen", "one picture");
                None
            }
        };
        CxPort(&self.cx).audit("lab.vision", &format!("{} on {}", v.model, v.provider));
        let progress = format!("Asking {} on {}\u{2026}", v.model, v.provider);
        let (backend, codec, source) = (rig.vision.clone(), rig.codec.clone(), v.source.clone());
        let (core, user) = (self.cx.core.clone(), self.cx.session.user.clone());
        let cancel2 = cancel.clone();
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
            let (res, trace) = backend.ask(&req, &cancel2, &mut |_| {});
            let _ = tx.send(Msg::Log(Box::new(lab::vision_entry(&req, &trace, &res, now))));
            let out = res.map(|a| VisionOut { provider: v.provider.clone(), model: v.model.clone(), remote, text: a.text, sent: prepared.sent_line(), tokens: a.tokens, ms: trace.ms });
            let _ = tx.send(Msg::Vision(Box::new(out)));
        });
        self.job = Some(Running { rx, cancel, progress, picture: false });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::LabTile;
    use crate::apps::App;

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

    #[test]
    fn the_tile_opens_the_lab_app_and_names_it_like_the_usual_screen() {
        let t = LabTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Lab", false));
    }
}
