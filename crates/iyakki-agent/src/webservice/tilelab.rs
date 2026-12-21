//! The `lab` domain of the browser tile host (F-SDK-1064): what the LAB tile (`iyakki-app-lab`, the wire is `iyakki_sdk_tile::lab`) asks of the core, answered over the
//! SDK's `LabPort`: the model lists, a picture or a vision job, the video questions, the log and the copy.
//!
//! The real port is [`ServicesLab`] (F-SDK-6002): the machine's model catalogue, the camera question and making a picture with the person's picture models (the same
//! backend the shell's `CoreLabPort` and the chat use). Asking about a picture FILE, saving (after a card), the copy, the log and the model lists are served since lane S3
//! (F-SDK-9402, `LabExtras`); the camera, the screen, the clipboard picture and the video stay with the LAB app on the computer and are refused in words. A machine with no port at all refuses each call in words as before.

use super::tiledomain::{lock, TileDomain};
use crate::services::Services;
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::lab::LabPort;
use std::sync::{Arc, Mutex};

/// Run one call of the tile on a port; the text is the JSON `CoreLab` decodes (`{"error": sentence}` is a refusal of the port).
pub fn call_on(port: &mut dyn LabPort, method: &str, json: &str) -> Result<String, String> {
    iyakki_sdk_tile::lab::serve(port, method, json)
}

/// One person's LAB domain over a port.
pub struct LabDomain(Mutex<Box<dyn LabPort + Send>>);

impl LabDomain {
    pub fn new(port: Box<dyn LabPort + Send>) -> LabDomain {
        LabDomain(Mutex::new(port))
    }
}

impl TileDomain for LabDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

/// The sentence of a machine whose browser tile cannot do what only the LAB app on the computer does (asking about a picture, a video, the clipboard, saving a file).
pub const LAB_AT_THE_COMPUTER: &str = "Asking about a picture or a video, saving to your Pictures folder and the clipboard are done in the LAB app on the computer. Here you can make pictures with your models.";

/// What a made-up or real machine gives the port: the model catalogue, the picture backend, whether there is a camera, and the vision check. Closures, so a test can
/// give made-up ones and the real set is built from the machine's services in [`ServicesLab::over_services`].
pub struct LabRig {
    pub catalogue: Arc<dyn Fn() -> iyakki_ui_sdk::lab::Catalogue + Send + Sync>,
    pub picture: Arc<dyn iyakki_shared::lab::PictureBackend>,
    pub has_camera: Arc<dyn Fn() -> bool + Send + Sync>,
    pub check_vision: Arc<dyn Fn(&str, &str) -> Result<iyakki_ui_sdk::lab::Sees, String> + Send + Sync>,
    /// F-SDK-9402: what a question about a picture file, saving, the copy and refreshing the lists need. `None`: those stay at the computer, said in words.
    pub extras: Option<LabExtras>,
}

/// What the LAB calls beyond making a picture reach (F-SDK-9402): the vision model, the person's own files (read under their file rules, saved by the core's file
/// change that asks the person), their clipboard slot and the providers' model lists. Closures so a test gives made-up ones and `over_services` the real ones.
pub struct LabExtras {
    pub vision: Arc<dyn iyakki_shared::lab::VisionBackend>,
    /// The bytes of a file of the person's own home (the core's rules: no link, nothing hidden, inside the home, a size limit).
    pub read_file: Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>,
    /// Ask to save `bytes` as the file `name` in the person's home (the person answers a card): the sentence to show.
    pub save_file: Arc<dyn Fn(&str, &[u8]) -> Result<String, String> + Send + Sync>,
    /// Put text in the person's own clipboard slot.
    pub copy: Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>,
    /// Read the providers' model lists again: the sentence to show.
    pub refresh: Arc<dyn Fn() -> Result<String, String> + Send + Sync>,
    /// One camera picture (JPEG or PNG bytes); the closure holds the red "camera in use" sign while it takes it and refuses in words when the person's policy has no camera.
    /// `None`: the camera stays at the computer.
    pub camera: Option<Arc<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>>,
    /// The screen as it is now: (width, height, straight RGBA). `None`: the screen stays at the computer.
    pub screen: Option<Arc<dyn Fn() -> Result<(u32, u32, Vec<u8>), String> + Send + Sync>>,
    /// The picture the person pasted into the page (F-SDK-9402a): PNG or JPEG bytes from their own picture slot; a sentence when the slot is empty. `None`: the clipboard
    /// picture stays at the computer.
    pub clipboard_picture: Option<Arc<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>>,
}

impl LabRig {
    #[cfg(test)]
    pub fn new(
        catalogue: Arc<dyn Fn() -> iyakki_ui_sdk::lab::Catalogue + Send + Sync>,
        picture: Arc<dyn iyakki_shared::lab::PictureBackend>,
        has_camera: Arc<dyn Fn() -> bool + Send + Sync>,
        check_vision: Arc<dyn Fn(&str, &str) -> Result<iyakki_ui_sdk::lab::Sees, String> + Send + Sync>,
    ) -> LabRig {
        LabRig { catalogue, picture, has_camera, check_vision, extras: None }
    }

    /// Give the rig the calls of F-SDK-9402.
    pub fn with_extras(mut self, extras: LabExtras) -> LabRig {
        self.extras = Some(extras);
        self
    }
}

/// The longest side of a screen picture that is sent (a bigger screen is made smaller first).
const SCREEN_MAX_SIDE: u32 = 1280;

/// The screen as a PNG no bigger than [`SCREEN_MAX_SIDE`] on a side: straight RGBA in (a screen is opaque), shrunk with a smooth filter, encoded once.
fn screen_png(w: u32, h: u32, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 || w as u64 * h as u64 > 64_000_000 || rgba.len() as u64 != w as u64 * h as u64 * 4 {
        return Err("The screen picture was empty or damaged.".into());
    }
    let mut full = tiny_skia::Pixmap::new(w, h).ok_or("The screen picture has no size.")?;
    full.data_mut().copy_from_slice(&rgba);
    for px in full.data_mut().chunks_exact_mut(4) {
        px[3] = 255;
    }
    let k = (SCREEN_MAX_SIDE as f32 / w.max(h) as f32).min(1.0);
    let small = if k >= 1.0 {
        full
    } else {
        let (sw, sh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        let mut out = tiny_skia::Pixmap::new(sw, sh).ok_or("The screen picture has no size.")?;
        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        out.draw_pixmap(0, 0, full.as_ref(), &paint, tiny_skia::Transform::from_scale(sw as f32 / w as f32, sh as f32 / h as f32), None);
        out
    };
    small.encode_png().map_err(|e| format!("The screen picture could not be prepared ({e})."))
}

/// The biggest picture file a question about a file sends (the LAB app on the computer makes a bigger one smaller).
const MAX_VISION_BYTES: usize = 4 * 1024 * 1024;
/// How many made pictures are kept to be saved, newest last.
const KEPT_PICTURES: usize = 4;

/// One running job: where its answer will be put, and the line to show meanwhile.
struct Running {
    done: Arc<Mutex<Option<Result<iyakki_ui_sdk::lab::PictureOut, String>>>>,
    progress: String,
}

/// The LAB picture models for the browser tile (F-SDK-6002): the machine's model catalogue, whether there is a camera, and making a picture with a picture model of the
/// person's providers, one job at a time. A provider on another computer is used only after the person agreed in this session (`consent`, audited). Every start is one audit
/// line by name (no prompt in it). The picture comes back as plain RGBA no larger than 512 on a side (under the SDK's image limit); the file's own bytes are not kept here.
/// Asking about a picture or a video, saving a picture, the clipboard and refreshing the model lists stay with the LAB app on the computer and are refused in words
/// ([`LAB_AT_THE_COMPUTER`]; new row F-SDK-9402). To remove: delete this type and its arm in `real.rs`; the browser then refuses every lab call in words as before.
pub struct ServicesLab {
    rig: LabRig,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    approved: std::collections::BTreeSet<String>,
    job: Option<Running>,
    next_id: u64,
    log: Vec<String>,
    /// F-SDK-9402: the vision job that runs (its answer is put here), and the file bytes of the last pictures made, by number, so one can be saved.
    vision_job: Option<Arc<Mutex<Option<Result<iyakki_ui_sdk::lab::VisionOut, String>>>>>,
    kept: Arc<Mutex<Vec<(u64, Vec<u8>, &'static str)>>>,
}

impl ServicesLab {
    pub fn new(rig: LabRig, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesLab {
        ServicesLab { rig, audit, approved: Default::default(), job: None, next_id: 1, log: Vec::new(), vision_job: None, kept: Default::default() }
    }

    /// The real rig, over the machine's services and the person's policy (the camera needs the CAMERA app).
    pub fn over_services(svc: Arc<Services>, files: Arc<dyn iyakki_core_api::Files>, user: &str, policy: &Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesLab {
        let allowed = policy.apps.contains(&iyakki_sec::policy::App::Camera);
        let (s1, s2, s3) = (svc.clone(), svc.clone(), svc.clone());
        let (f1, f2, u1, u2, s4) = (files.clone(), files, user.to_string(), user.to_string(), svc.clone());
        let (u3, may_refresh) = (user.to_string(), policy.manage_settings);
        let (s5, s6, u4, u5, u6) = (svc.clone(), svc.clone(), user.to_string(), user.to_string(), user.to_string());
        let extras = LabExtras {
            vision: Arc::new(crate::labkit::ServicesBackend(svc.clone())),
            read_file: Arc::new(move |path| f1.read_bytes(&u1, path, MAX_VISION_BYTES)),
            // the core's file change: nothing is written until the person answers its card (the stricter choice: no silent write into the home)
            save_file: Arc::new(move |name, bytes| {
                f2.change(&u2, &iyakki_core_api::files::FileChange::SaveBytes { path: name.to_string(), bytes: bytes.to_vec() }).map(|ask| format!("Asked to save {name}: answer the card to keep it. ({})", ask.summary))
            }),
            copy: Arc::new(move |t| if super::tiles::clipboard_put(&u3, t) { Ok(()) } else { Err("The clipboard is full or the text is too long (64 KiB at most).".to_string()) }),
            refresh: Arc::new(move || if may_refresh { Ok(s4.refresh_model_lists()) } else { Err("Reading the model lists again changes the settings: ask an administrator.".to_string()) }),
            camera: Some(Arc::new(move || {
                if !allowed {
                    return Err("The camera is not allowed for your account.".to_string());
                }
                let cam = iyakki_agent_api::ServicesHandle::camera(&*s5).backend().ok_or("The camera service is not ready yet. Try again in a moment.")?;
                // the red "camera in use" sign shows while this guard lives
                let _busy = iyakki_agent_api::CameraBusy::begin(iyakki_agent_api::ServicesHandle::camera(&*s5), &u4, "taking a picture in LAB");
                cam.photo_bytes()
            })),
            screen: Some(Arc::new(move || {
                let f = iyakki_agent_api::ServicesHandle::screen(&*s6).request(&u5, std::time::Duration::from_secs(10))?;
                Ok((f.w, f.h, f.rgba))
            })),
            clipboard_picture: Some(Arc::new(move || super::tiles::clipboard_image_get(&u6).ok_or_else(|| "The clipboard holds no picture: paste one into the page first.".to_string()))),
        };
        let rig = LabRig {
            catalogue: Arc::new(move || crate::labkit::catalogue(&s1)),
            picture: Arc::new(crate::labkit::ServicesBackend(svc)),
            has_camera: Arc::new(move || allowed && iyakki_agent_api::ServicesHandle::camera(&*s2).backend().is_some_and(|b| !b.cameras().is_empty())),
            check_vision: Arc::new(move |provider, model| {
                let c = crate::labkit::catalogue(&s3);
                crate::labkit::check_vision_model(&c, &s3, provider, model)
            }),
            extras: None,
        }
        .with_extras(extras);
        ServicesLab::new(rig, audit)
    }

    /// F-SDK-9402: a question about a picture file of the person's own home, asked of a vision model on a thread of its own. The file is read under the core's file rules
    /// and must be a picture of at most 4 MiB; another computer is used only after the person agreed in this session; the audit line names the model and provider, never
    /// the question or the file.
    fn start_vision(&mut self, v: iyakki_ui_sdk::lab::VisionJob) -> Result<(), String> {
        use iyakki_ui_sdk::lab::{Source, VisionOut};
        let Some(x) = &self.rig.extras else { return Err(LAB_AT_THE_COMPUTER.into()) };
        // the camera and the screen are asked for one picture each, only when the page asks (the person's click); the clipboard picture is the one the person pasted into the page (F-SDK-9402a)
        let remote = self.model_remote(&v.provider, &v.model);
        if remote && !self.approved.contains(&v.provider) {
            return Err(format!("Nothing was sent: you have not agreed to send to {} in this session.", v.provider));
        }
        let bytes = match &v.source {
            Source::File(path) => (x.read_file)(path)?,
            Source::Camera => {
                let grab = x.camera.as_ref().ok_or_else(|| LAB_AT_THE_COMPUTER.to_string())?;
                let b = grab()?;
                (self.audit)("lab.camera", "one picture");
                b
            }
            Source::Screen => {
                let grab = x.screen.as_ref().ok_or_else(|| LAB_AT_THE_COMPUTER.to_string())?;
                let (w, h, rgba) = grab()?;
                let b = screen_png(w, h, rgba)?;
                (self.audit)("lab.screen", "one picture");
                b
            }
            Source::Clipboard => {
                let grab = x.clipboard_picture.as_ref().ok_or_else(|| LAB_AT_THE_COMPUTER.to_string())?;
                let b = grab()?;
                (self.audit)("lab.clipboard", "one picture");
                b
            }
        };
        if bytes.len() > MAX_VISION_BYTES {
            return Err("That picture is bigger than 4 MB. Choose a smaller one, or make it smaller in the LAB app on the computer.".into());
        }
        let size = iyakki_picdecode::lesson::flat_within(&bytes, 64.0, 64).map_err(|_| "That file is not a picture IYAKKI can read (PNG, JPEG, GIF, WebP or SVG).".to_string())?.original;
        (self.audit)("lab.vision", &format!("{} on {}", v.model, v.provider));
        let slot = Arc::new(Mutex::new(None));
        let (s2, backend, v2, sent) = (slot.clone(), x.vision.clone(), v.clone(), format!("Sending {}x{}, {} (as it is: nothing was made smaller)", size.0, size.1, iyakki_shared::lab::bytes_text(bytes.len() as u64)));
        std::thread::Builder::new()
            .name("lab-vision".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let req = iyakki_shared::lab::VisionRequest { provider: v2.provider.clone(), model: v2.model.clone(), question: v2.question.clone(), images: vec![bytes] };
                let (res, _trace) = backend.ask(&req, &std::sync::atomic::AtomicBool::new(false), &mut |_| {});
                let out = res.map(|a| VisionOut { provider: v2.provider.clone(), model: v2.model.clone(), remote, text: a.text, sent, tokens: a.tokens, ms: started.elapsed().as_millis() as u64 });
                *s2.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(out);
            })
            .map_err(|e| format!("The question could not be started ({e})."))?;
        self.log.push(format!("vision {} on {}: started", v.model, v.provider));
        self.vision_job = Some(slot);
        Ok(())
    }

    fn model_remote(&self, provider: &str, model: &str) -> bool {
        let c = (self.rig.catalogue)();
        c.pictures.iter().chain(c.vision.iter()).chain(c.chat_other.iter()).find(|m| m.provider == provider && m.model == model).is_none_or(|m| m.remote)
    }
}

impl LabPort for ServicesLab {
    fn catalogue(&mut self) -> iyakki_ui_sdk::lab::Catalogue {
        (self.rig.catalogue)()
    }
    fn has_camera(&mut self) -> bool {
        (self.rig.has_camera)()
    }
    fn check_vision(&mut self, provider: &str, model: &str) -> Result<iyakki_ui_sdk::lab::Sees, String> {
        (self.rig.check_vision)(provider, model)
    }
    fn consent(&mut self, provider: &str) {
        self.approved.insert(provider.to_string());
        (self.audit)("lab.consent", provider);
    }
    fn start(&mut self, job: iyakki_ui_sdk::lab::Job) -> Result<(), String> {
        use iyakki_ui_sdk::canvas::{Image, ImageFormat};
        use iyakki_ui_sdk::lab::{Job, PictureOut};
        if self.job.is_some() || self.vision_job.is_some() {
            return Err("A job is running already; wait for it or stop it.".into());
        }
        let req = match job {
            Job::Picture(req) => req,
            // F-SDK-9402: a question about a picture FILE of the person's own home; the camera, the screen and the clipboard picture stay at the computer
            Job::Vision(v) => return self.start_vision(v),
        };
        let remote = self.model_remote(&req.provider, &req.model);
        if remote && !self.approved.contains(&req.provider) {
            return Err(format!("Nothing was sent: you have not agreed to send to {} in this session.", req.provider));
        }
        // the model and the provider by name, never the prompt
        (self.audit)("lab.picture", &format!("{} on {}", req.model, req.provider));
        let progress = format!("Drawing with {} on {}\u{2026}", req.model, req.provider);
        let (done, backend, id) = (Arc::new(Mutex::new(None)), self.rig.picture.clone(), self.next_id);
        self.next_id += 1;
        let (slot, r2, kept) = (done.clone(), req.clone(), self.kept.clone());
        std::thread::Builder::new()
            .name("lab-picture".into())
            .spawn(move || {
                let (res, trace) = backend.draw(&r2);
                let out = res.and_then(|(bytes, ext)| {
                    // plain RGBA within 512 on a side: under the SDK's one-megabyte image limit (the app saves nothing here)
                    let f = iyakki_picdecode::lesson::flat_within(&bytes, 512.0, 512).map_err(|e| format!("The server answered, but not with a picture IYAKKI can show ({e})."))?;
                    // the file's own bytes are kept (the last few) so the person can save the picture
                    {
                        let mut k = kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        k.push((id, bytes, ext));
                        if k.len() > KEPT_PICTURES {
                            k.remove(0);
                        }
                    }
                    Ok(PictureOut {
                        id,
                        provider: r2.provider.clone(),
                        model: r2.model.clone(),
                        remote,
                        prompt: r2.prompt.clone(),
                        negative: r2.negative.clone().unwrap_or_default(),
                        seed: r2.seed,
                        asked: (r2.width, r2.height),
                        size: f.original,
                        steps: trace.steps,
                        ms: trace.ms,
                        view: Image { format: ImageFormat::Rgba, width: f.width, height: f.height, seq: id, data: Arc::new(f.rgba) },
                    })
                });
                *slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(out);
            })
            .map_err(|e| format!("The picture job could not start ({e})."))?;
        self.log.push(format!("picture {} on {}: started", req.model, req.provider));
        self.job = Some(Running { done, progress });
        Ok(())
    }

    fn poll(&mut self) -> iyakki_ui_sdk::lab::Poll {
        use iyakki_ui_sdk::lab::Poll;
        if let Some(v) = &self.vision_job {
            let ended = v.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            return match ended {
                Some(r) => {
                    self.log.push(match &r {
                        Ok(o) => format!("vision {} on {}: done in {} ms", o.model, o.provider, o.ms),
                        Err(e) => format!("vision: failed ({e})"),
                    });
                    self.vision_job = None;
                    Poll::VisionDone(r)
                }
                None => Poll::Running("Asking the model\u{2026}".into()),
            };
        }
        let Some(j) = &self.job else { return Poll::Idle };
        let ended = j.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        match ended {
            Some(r) => {
                let line = match &r {
                    Ok(p) => format!("picture {} on {}: done in {} ms", p.model, p.provider, p.ms),
                    Err(e) => format!("picture: failed ({e})"),
                };
                self.log.push(line);
                self.job = None;
                Poll::PictureDone(r)
            }
            None => Poll::Running(j.progress.clone()),
        }
    }

    fn cancel(&mut self) {
        // a call already sent is not recalled: its answer is dropped with the job
        self.job = None;
        self.vision_job = None;
    }

    fn save_picture(&mut self, id: u64) -> Result<String, String> {
        let Some(x) = &self.rig.extras else { return Err(LAB_AT_THE_COMPUTER.into()) };
        let (bytes, ext) = {
            let k = self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some((_, b, e)) = k.iter().find(|p| p.0 == id) else { return Err("There is no picture with that number to save: make one first (the last few are kept).".into()) };
            (b.clone(), *e)
        };
        let name = format!("Pictures/lab-{id}.{ext}");
        (self.audit)("lab.save", &name);
        (x.save_file)(&name, &bytes)
    }
    fn refresh_models(&mut self) -> Result<String, String> {
        let Some(x) = &self.rig.extras else { return Err(LAB_AT_THE_COMPUTER.into()) };
        (self.audit)("lab.refresh", "models");
        (x.refresh)()
    }
    fn copy(&mut self, text: &str) -> Result<String, String> {
        let Some(x) = &self.rig.extras else { return Err(LAB_AT_THE_COMPUTER.into()) };
        // the audit line names the call, never the text
        (self.audit)("lab.copy", "log");
        (x.copy)(text)?;
        Ok("Copied. Paste it where you want it.".into())
    }
    fn clear_log(&mut self) -> Result<(), String> {
        self.log.clear();
        Ok(())
    }
    fn log(&mut self) -> Vec<String> {
        self.log.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webservice::tiledomain::scripted::MemDomain;
    use iyakki_ui_sdk::lab::MemLab;
    use serde_json::Value;

    #[test]
    fn a_domain_over_a_made_up_port_lists_the_models_and_makes_a_picture_and_says_a_refusal_in_words_and_an_unknown_method_is_an_error() {
        let d = MemDomain::new(MemLab::demo, |p: &mut MemLab, _a, m, j| call_on(p, m, j));
        let audit = |_: &str, _: &str| {};
        let c: Value = serde_json::from_str(&d.call("catalogue", "{}", &audit).unwrap()).unwrap();
        assert_eq!(c["pictures"].as_array().unwrap().len(), 2);
        let model = c["pictures"][0].clone();
        let job = serde_json::json!({"job": {"kind": "picture", "request": {"provider": model["provider"], "model": model["model"], "prompt": "a fox", "negative": null, "width": 64, "height": 48, "steps": null, "seed": 3}}});
        assert_eq!(d.call("start", &job.to_string(), &audit).unwrap(), "{}");
        let again: Value = serde_json::from_str(&d.call("start", &job.to_string(), &audit).unwrap()).unwrap();
        assert!(again["error"].as_str().unwrap().contains("running already"), "{again}");
        let done: Value = serde_json::from_str(&d.call("poll", "{}", &audit).unwrap()).unwrap();
        assert_eq!(done["state"], "picture");
        assert!(done["picture"]["view"]["data"].as_str().unwrap().len() > 100, "the bytes travel in base64");
        assert!(d.call("nope", "{}", &audit).is_err());
        assert!(d.call("log", "not json", &audit).is_err());
    }

    /// F-SDK-6002 (test first): the real port gives the catalogue and the camera answer, makes a picture with a picture model one job at a time and hands it back as plain RGBA
    /// within 512 on a side, refuses to send to another computer until the person agreed (audited), audits each start without the prompt, and says in words what only the LAB
    /// app on the computer does.
    #[test]
    fn the_real_port_makes_a_picture_one_job_at_a_time_after_consent_and_refuses_the_rest_in_words() {
        use iyakki_ui_sdk::lab::{Catalogue, ImageDefaults, Job, Kind, LabModel, PictureRequest, Poll, Sees};
        struct Draw(Mutex<Vec<String>>);
        impl iyakki_shared::lab::PictureBackend for Draw {
            fn draw(&self, r: &PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
                self.0.lock().unwrap().push(r.prompt.clone());
                let mut pm = tiny_skia::Pixmap::new(1024, 600).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(200, 20, 20, 255));
                (Ok((pm.encode_png().unwrap(), "png")), Default::default())
            }
        }
        let model = |p: &str, name: &str, remote: bool| LabModel { provider: p.into(), kind: Kind::OpenAi, model: name.into(), remote, place: if remote { "the internet" } else { "this computer" }, size_gb: None, defaults: Some(ImageDefaults { width: Some(512), height: Some(512), steps: Some(4) }), loaded: true, sees: Sees::Unknown, why: "listed".into() };
        let cat = Catalogue { pictures: vec![model("local", "sd", false), model("cloud", "image-1", true)], ..Default::default() };
        let draw = Arc::new(Draw(Mutex::new(vec![])));
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let rig = LabRig::new(Arc::new(move || cat.clone()), draw.clone(), Arc::new(|| true), Arc::new(|_, _| Ok(Sees::Yes)));
        let mut p = ServicesLab::new(rig, audit);
        assert_eq!(p.catalogue().pictures.len(), 2);
        assert!(p.has_camera());
        let req = |provider: &str, name: &str| PictureRequest { provider: provider.into(), model: name.into(), prompt: "a secret fox".into(), negative: None, width: 1024, height: 600, steps: None, seed: 7 };
        // another computer is refused until the person agreed, and nothing is sent
        let e = p.start(Job::Picture(req("cloud", "image-1"))).unwrap_err();
        assert!(e.contains("not agreed") && draw.0.lock().unwrap().is_empty(), "{e}");
        // this computer: runs, one at a time, ends once
        p.start(Job::Picture(req("local", "sd"))).unwrap();
        assert!(p.start(Job::Picture(req("local", "sd"))).unwrap_err().contains("running already"));
        let out = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::PictureDone(r) => Ok(r),
            Poll::Running(line) => {
                assert!(line.contains("sd"), "{line}");
                Err(format!("still running: {line}"))
            }
            other => panic!("{other:?}"),
        });
        let pic = out.unwrap();
        assert_eq!((pic.view.width, pic.view.height), (512, 300), "made small enough for the SDK's image limit");
        assert_eq!(pic.size, (1024, 600), "the picture's own size is reported");
        assert_eq!(pic.view.data.len(), 512 * 300 * 4);
        assert_eq!(&pic.view.data[0..4], &[200, 20, 20, 255]);
        assert!(matches!(p.poll(), Poll::Idle), "the end is given once");
        // after consent the other computer is used
        p.consent("cloud");
        p.start(Job::Picture(req("cloud", "image-1"))).unwrap();
        p.cancel();
        assert!(matches!(p.poll(), Poll::Idle), "a stopped job's answer is dropped");
        // what the audit says: by name, never the prompt
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("lab.consent cloud") && said.contains("lab.picture sd on local") && !said.contains("secret fox"), "{said}");
        assert!(p.log().iter().any(|l| l.contains("sd")));
        // what only the computer's LAB app does
        for e in [p.save_picture(1).unwrap_err(), p.refresh_models().unwrap_err(), p.start_video(&iyakki_ui_sdk::lab::VideoJob { provider: "a".into(), model: "b".into(), question: "q".into(), path: "p".into(), every: iyakki_ui_sdk::lab::Every::Frames(2) }).unwrap_err()] {
            assert!(e.contains("LAB app on the computer") || e.contains("ffmpeg"), "{e}");
        }
        let v = p.start(Job::Vision(iyakki_ui_sdk::lab::VisionJob { provider: "local".into(), model: "sd".into(), question: "q".into(), source: iyakki_ui_sdk::lab::Source::Camera })).unwrap_err();
        assert!(v.contains("LAB app on the computer"), "{v}");
    }

    /// F-SDK-9402 (lane S3, test first): what the LAB tile of a browser asks beyond making a picture. A question about a picture FILE of the person's own home goes to a
    /// vision model (read under the file rules, sent to another computer only after the person agreed, audited by model and provider and never by question), saving a
    /// picture asks the person on a card (the core's file change), the copy goes to the person's own clipboard slot, the log can be cleared and the model lists can be read
    /// again. The camera, the screen, the clipboard picture and the video stay at the computer, said in words. To remove: this test, `LabRig::with_extras` and the
    /// bodies of `save_picture`, `refresh_models`, `copy`, `clear_log` and the `Job::Vision` arm.
    #[test]
    fn a_picture_file_is_asked_about_a_picture_is_saved_after_a_card_and_the_copy_the_log_and_the_lists_work() {
        use iyakki_shared::lab::{CallTrace, VisionAnswer, VisionBackend, VisionRequest};
        use iyakki_ui_sdk::lab::{Catalogue, Job, Kind, LabModel, PictureRequest, Poll, Sees, Source, VisionJob};
        struct Eyes(Mutex<Vec<String>>);
        impl VisionBackend for Eyes {
            fn ask(&self, r: &VisionRequest, _c: &std::sync::atomic::AtomicBool, on_text: &mut dyn FnMut(&str)) -> (Result<VisionAnswer, String>, CallTrace) {
                self.0.lock().unwrap().push(format!("{} {} bytes", r.question, r.images.iter().map(Vec::len).sum::<usize>()));
                on_text("A red ");
                (Ok(VisionAnswer { text: "A red square.".into(), tokens: Some((10, 4)), streamed: true }), CallTrace::default())
            }
        }
        struct Draw;
        impl iyakki_shared::lab::PictureBackend for Draw {
            fn draw(&self, _r: &PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
                let mut pm = tiny_skia::Pixmap::new(64, 48).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(200, 20, 20, 255));
                (Ok((pm.encode_png().unwrap(), "png")), Default::default())
            }
        }
        let model = |p: &str, name: &str, remote: bool| LabModel { provider: p.into(), kind: Kind::OpenAi, model: name.into(), remote, place: if remote { "the internet" } else { "this computer" }, size_gb: None, defaults: None, loaded: true, sees: Sees::Yes, why: "listed".into() };
        let cat = Catalogue { pictures: vec![model("local", "sd", false)], vision: vec![model("local", "eye", false), model("cloud", "eye-big", true)], ..Default::default() };
        let mut pm = tiny_skia::Pixmap::new(32, 32).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 20, 20, 255));
        let png = pm.encode_png().unwrap();
        let eyes = Arc::new(Eyes(Mutex::new(vec![])));
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let saved = Arc::new(Mutex::new(Vec::<(String, usize)>::new()));
        let (copied, s2, png2) = (Arc::new(Mutex::new(Vec::<String>::new())), saved.clone(), png.clone());
        let c2 = copied.clone();
        let rig = LabRig::new(Arc::new(move || cat.clone()), Arc::new(Draw), Arc::new(|| false), Arc::new(|_, _| Ok(Sees::Yes))).with_extras(LabExtras {
            vision: eyes.clone(),
            read_file: Arc::new(move |path| if path == "Pictures/red.png" { Ok(png2.clone()) } else { Err("The file is not there, or you may not open it.".into()) }),
            save_file: Arc::new(move |name, bytes| {
                s2.lock().unwrap().push((name.to_string(), bytes.len()));
                Ok(format!("Asked to save {name}: answer the card to keep it."))
            }),
            copy: Arc::new(move |t| {
                c2.lock().unwrap().push(t.to_string());
                Ok(())
            }),
            refresh: Arc::new(|| Ok("Read the lists of 2 providers.".into())),
            camera: None,
            screen: None,
            clipboard_picture: None,
        });
        let mut p = ServicesLab::new(rig, audit);
        let vision = |provider: &str, model: &str, path: &str| Job::Vision(VisionJob { provider: provider.into(), model: model.into(), question: "what is secret here".into(), source: Source::File(path.into()) });
        let wait = |p: &mut ServicesLab| iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::VisionDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        });
        // a file of the person's own: asked, answered once, audited by model and provider and never by the question
        p.start(vision("local", "eye", "Pictures/red.png")).unwrap();
        let out = wait(&mut p).unwrap();
        assert_eq!((out.text.as_str(), out.remote), ("A red square.", false));
        assert!(out.sent.contains("32x32") || out.sent.contains("Sending"), "{}", out.sent);
        assert!(eyes.0.lock().unwrap()[0].contains("what is secret here"), "the model got the question");
        assert!(matches!(p.poll(), Poll::Idle), "the end is given once");
        // a file that is not there is a sentence and nothing is sent; another computer needs the person's yes first
        assert!(p.start(vision("local", "eye", "Pictures/none.png")).unwrap_err().contains("not there"));
        assert!(p.start(vision("cloud", "eye-big", "Pictures/red.png")).unwrap_err().contains("not agreed"));
        assert_eq!(eyes.0.lock().unwrap().len(), 1, "nothing more was sent");
        p.consent("cloud");
        p.start(vision("cloud", "eye-big", "Pictures/red.png")).unwrap();
        assert!(wait(&mut p).unwrap().remote);
        // a rig with no camera or screen to give, and the clipboard picture, stay at the computer (F-SDK-9402: a rig that gives a camera and a screen is the next test)
        for s in [Source::Camera, Source::Screen, Source::Clipboard] {
            let e = p.start(Job::Vision(VisionJob { provider: "local".into(), model: "eye".into(), question: "q".into(), source: s })).unwrap_err();
            assert!(e.contains("LAB app on the computer"), "{e}");
        }
        // a picture made here is kept by number and saved after a card; a number that is not there is a sentence
        assert!(p.save_picture(99).unwrap_err().contains("no picture"));
        let req = PictureRequest { provider: "local".into(), model: "sd".into(), prompt: "a fox".into(), negative: None, width: 64, height: 48, steps: None, seed: 1 };
        p.start(Job::Picture(req)).unwrap();
        let pic = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::PictureDone(r) => Ok(r),
            _ => Err("running".to_string()),
        })
        .unwrap();
        let said = p.save_picture(pic.id).unwrap();
        assert!(said.contains("card"), "{said}");
        let kept = saved.lock().unwrap().clone();
        assert!(kept.len() == 1 && kept[0].0.starts_with("Pictures/") && kept[0].0.ends_with(".png") && kept[0].1 > 50, "{kept:?}");
        // the copy, the log and the lists
        assert!(p.copy("a line of the log").is_ok());
        assert_eq!(copied.lock().unwrap().clone(), vec!["a line of the log".to_string()]);
        assert!(!p.log().is_empty());
        p.clear_log().unwrap();
        assert!(p.log().is_empty());
        assert!(p.refresh_models().unwrap().contains("2 providers"));
        // by name, never the question or the text copied
        let all = lines.lock().unwrap().join("|");
        assert!(all.contains("lab.vision eye on local") && all.contains("lab.save") && all.contains("lab.refresh") && !all.contains("secret here") && !all.contains("a line of the log"), "{all}");
    }

    /// F-SDK-9402 (real vision backend over a real socket, real picture file, 2026-12-20): the person's REAL picture file is read from a real folder, the services' REAL
    /// vision backend (`labkit::ServicesBackend`: the provider set in Settings, the real HTTP client and the real chat streamer) sends it to a model server on a real loopback
    /// socket (the model server is the true edge: a stand-in that answers a line) as the picture bytes in the request body with the question, and the answer comes back once.
    /// The audit line names the model and the provider, never the question. To remove: delete this test.
    #[test]
    fn a_real_picture_file_is_sent_to_a_model_server_on_a_real_socket_by_the_real_vision_backend_and_the_answer_comes_back_once() {
        use crate::providers::{Kind as PKind, ProviderCfg};
        use iyakki_ui_sdk::lab::{Catalogue, Job, Kind, LabModel, Poll, Sees, Source, VisionJob};
        let dir = crate::testdir::unique("iyakki-lab-real", "vision-socket");
        let quick: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
        let svc = crate::services::Services::open(&dir.join("svc"), quick.clone(), quick).unwrap();
        let (url, seen) = crate::testfix::loopback_model("A red square.");
        {
            let mut cfg = svc.settings.lock().unwrap();
            let mut pc = ProviderCfg::new("local", PKind::Compat);
            pc.base_url = Some(url);
            pc.models = vec!["eye".into()];
            cfg.upsert_provider(pc).unwrap();
        }
        let mut pm = tiny_skia::Pixmap::new(32, 32).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 20, 20, 255));
        let png = pm.encode_png().unwrap();
        std::fs::create_dir_all(dir.join("Pictures")).unwrap();
        std::fs::write(dir.join("Pictures").join("red.png"), &png).unwrap();
        let root = dir.clone();
        let model = |p: &str, name: &str| LabModel { provider: p.into(), kind: Kind::OpenAi, model: name.into(), remote: false, place: "this computer", size_gb: None, defaults: None, loaded: true, sees: Sees::Yes, why: "listed".into() };
        let cat = Catalogue { vision: vec![model("local", "eye")], ..Default::default() };
        struct NoDraw;
        impl iyakki_shared::lab::PictureBackend for NoDraw {
            fn draw(&self, _r: &iyakki_ui_sdk::lab::PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
                (Err("no picture model here".into()), Default::default())
            }
        }
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let rig = LabRig::new(Arc::new(move || cat.clone()), Arc::new(NoDraw), Arc::new(|| false), Arc::new(|_, _| Ok(Sees::Yes))).with_extras(LabExtras {
            vision: Arc::new(crate::labkit::ServicesBackend(svc.clone())),
            read_file: Arc::new(move |path| std::fs::read(root.join(path)).map_err(|_| "The file is not there, or you may not open it.".to_string())),
            save_file: Arc::new(|_, _| Err("not in this test".into())),
            copy: Arc::new(|_| Ok(())),
            refresh: Arc::new(|| Ok(String::new())),
            camera: None,
            screen: None,
            clipboard_picture: None,
        });
        let mut p = ServicesLab::new(rig, audit);
        p.start(Job::Vision(VisionJob { provider: "local".into(), model: "eye".into(), question: "what colour is it, secretly".into(), source: Source::File("Pictures/red.png".into()) })).unwrap();
        let out = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::VisionDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        })
        .expect("the real backend answered");
        assert_eq!((out.text.as_str(), out.remote), ("A red square.", false));
        assert!(matches!(p.poll(), Poll::Idle), "the end is given once");
        {
            let s = seen.lock().unwrap();
            assert_eq!(s.len(), 1, "one request reached the socket");
            assert!(s[0].0.starts_with("POST /v1/chat/completions") && s[0].1.contains("what colour is it, secretly") && s[0].1.contains("iVBORw0KGgo"), "the PNG bytes (base64) are in the request body: {:?}", &s[0].0);
        }
        assert!(p.start(Job::Vision(VisionJob { provider: "local".into(), model: "eye".into(), question: "q".into(), source: Source::File("Pictures/none.png".into()) })).unwrap_err().contains("not there"));
        assert_eq!(seen.lock().unwrap().len(), 1, "nothing was sent for a file that is not there");
        let all = lines.lock().unwrap().join("|");
        assert!(all.contains("lab.vision eye on local") && !all.contains("secretly"), "{all}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F-SDK-6002 (real picture backend over a real socket, 2026-12-20): the LAB port makes a picture through the services' REAL picture backend (`labkit::ServicesBackend`: the
    /// provider set in Settings, the real HTTP client, the OpenAI-style images call) against a picture server on a real loopback socket (the true edge: a stand-in that answers
    /// one real PNG as base64). The request carries the prompt and the size; the PNG that comes back is decoded and scaled for the SDK; the end is given once; a server that
    /// answers an error gives a sentence and no picture. The audit line names the model and the provider, never the prompt. To remove: delete this test.
    #[test]
    fn a_picture_is_made_by_the_real_backend_on_a_real_socket_and_a_server_that_fails_gives_a_sentence() {
        use crate::providers::{Kind as PKind, ProviderCfg};
        use iyakki_ui_sdk::lab::{Catalogue, ImageDefaults, Job, Kind, LabModel, PictureRequest, Poll, Sees};
        use std::io::{Read, Write};
        let mut pm = tiny_skia::Pixmap::new(640, 400).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(30, 160, 60, 255));
        let b64 = iyakki_shared::story::base64_encode(&pm.encode_png().unwrap());
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<(String, String)>>> = Default::default();
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        if buf.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&buf).to_string();
                let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                s2.lock().unwrap().push((text.lines().next().unwrap_or("").to_string(), body.clone()));
                let (status, out) = if body.contains("explode") { ("500 Internal Server Error", "boom".to_string()) } else { ("200 OK", format!(r#"{{"created":1,"data":[{{"b64_json":"{b64}"}}]}}"#)) };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
            }
        });
        let dir = crate::testdir::unique("iyakki-lab-real", "picture-socket");
        let quick: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
        let svc = crate::services::Services::open(&dir.join("svc"), quick.clone(), quick).unwrap();
        {
            let mut cfg = svc.settings.lock().unwrap();
            let mut pc = ProviderCfg::new("local", PKind::Compat);
            pc.base_url = Some(format!("http://127.0.0.1:{port}/v1"));
            pc.models = vec!["sd".into()];
            cfg.upsert_provider(pc).unwrap();
        }
        let model = LabModel { provider: "local".into(), kind: Kind::OpenAi, model: "sd".into(), remote: false, place: "this computer", size_gb: None, defaults: Some(ImageDefaults { width: Some(512), height: Some(512), steps: Some(4) }), loaded: true, sees: Sees::Unknown, why: "listed".into() };
        let cat = Catalogue { pictures: vec![model], ..Default::default() };
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l3 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l3.lock().unwrap().push(format!("{a} {s}")));
        let rig = LabRig::new(Arc::new(move || cat.clone()), Arc::new(crate::labkit::ServicesBackend(svc.clone())), Arc::new(|| false), Arc::new(|_, _| Ok(Sees::Yes)));
        let mut p = ServicesLab::new(rig, audit);
        let req = |prompt: &str| PictureRequest { provider: "local".into(), model: "sd".into(), prompt: prompt.into(), negative: None, width: 640, height: 400, steps: Some(4), seed: 7 };
        p.start(Job::Picture(req("a secret fox"))).unwrap();
        let pic = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::PictureDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        })
        .expect("the real backend made a picture");
        assert_eq!(pic.size, (640, 400), "the picture's own size is reported");
        assert!(pic.view.width <= 512 && pic.view.width > 0 && pic.view.height > 0, "{}x{}", pic.view.width, pic.view.height);
        assert_eq!(&pic.view.data[0..4], &[30, 160, 60, 255], "the real PNG was decoded");
        assert!(matches!(p.poll(), Poll::Idle), "the end is given once");
        {
            let s = seen.lock().unwrap();
            assert_eq!(s.len(), 1, "one request reached the socket");
            assert!(s[0].0.starts_with("POST /v1/images/generations") && s[0].1.contains("a secret fox") && s[0].1.contains("640x400"), "{:?}", s[0]);
        }
        // a server that fails: a sentence, no picture, and the port is free again for the next job
        p.start(Job::Picture(req("explode please"))).unwrap();
        let e = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::PictureDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        })
        .err()
        .expect("the failure is told");
        assert!(!e.is_empty() && !e.contains("explode please"), "{e}");
        assert!(matches!(p.poll(), Poll::Idle));
        let all = lines.lock().unwrap().join("|");
        assert!(all.contains("lab.picture sd on local") && !all.contains("secret fox") && !all.contains("explode"), "{all}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F-SDK-9402a (real clipboard slot, real vision backend, real socket, 2026-12-20): the picture a person pasted sits in the tile host's REAL per-person slot
    /// (`tiles::clipboard_image_put`, what the page's paste calls), the services' REAL vision backend sends it to a model server on a real loopback socket as the picture bytes
    /// in the request body, and another person's empty slot sends nothing. The model server is the true edge: a stand-in that answers a line. Video frames are not covered
    /// (F-SDK-9402b is parked). To remove: delete this test.
    #[test]
    fn a_pasted_picture_in_the_real_slot_is_sent_by_the_real_vision_backend_over_a_real_socket_and_an_empty_slot_sends_nothing() {
        use crate::providers::{Kind as PKind, ProviderCfg};
        use iyakki_ui_sdk::lab::{Catalogue, Job, Kind, LabModel, Poll, Sees, Source, VisionJob};
        let dir = crate::testdir::unique("iyakki-lab-real", "clip-socket");
        let quick: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
        let svc = crate::services::Services::open(&dir.join("svc"), quick.clone(), quick).unwrap();
        let (url, seen) = crate::testfix::loopback_model("A blue square.");
        {
            let mut cfg = svc.settings.lock().unwrap();
            let mut pc = ProviderCfg::new("local", PKind::Compat);
            pc.base_url = Some(url);
            pc.models = vec!["eye".into()];
            cfg.upsert_provider(pc).unwrap();
        }
        let mut pm = tiny_skia::Pixmap::new(24, 24).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(20, 20, 220, 255));
        let png = pm.encode_png().unwrap();
        let (me, other) = (format!("clip-me-{}", std::process::id()), format!("clip-other-{}", std::process::id()));
        assert!(crate::webservice::tiles::clipboard_image_put(&me, &png), "the real slot keeps a real picture");
        assert!(!crate::webservice::tiles::clipboard_image_put(&other, b"not a picture"), "the real slot refuses bytes that are no picture");
        let model = |p: &str, name: &str| LabModel { provider: p.into(), kind: Kind::OpenAi, model: name.into(), remote: false, place: "this computer", size_gb: None, defaults: None, loaded: true, sees: Sees::Yes, why: "listed".into() };
        let cat = Catalogue { vision: vec![model("local", "eye")], ..Default::default() };
        struct NoDraw;
        impl iyakki_shared::lab::PictureBackend for NoDraw {
            fn draw(&self, _r: &iyakki_ui_sdk::lab::PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
                (Err("no picture model here".into()), Default::default())
            }
        }
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let build = |user: String, cat: Catalogue| {
            let rig = LabRig::new(Arc::new(move || cat.clone()), Arc::new(NoDraw), Arc::new(|| false), Arc::new(|_, _| Ok(Sees::Yes))).with_extras(LabExtras {
                vision: Arc::new(crate::labkit::ServicesBackend(svc.clone())),
                read_file: Arc::new(|_| Err("no file".into())),
                save_file: Arc::new(|_, _| Err("not in this test".into())),
                copy: Arc::new(|_| Ok(())),
                refresh: Arc::new(|| Ok(String::new())),
                camera: None,
                screen: None,
                clipboard_picture: Some(Arc::new(move || crate::webservice::tiles::clipboard_image_get(&user).ok_or_else(|| "The clipboard holds no picture: paste one into the page first.".to_string()))),
            });
            ServicesLab::new(rig, audit.clone())
        };
        let ask = || Job::Vision(VisionJob { provider: "local".into(), model: "eye".into(), question: "what colour, secretly".into(), source: Source::Clipboard });
        let mut p = build(me.clone(), cat.clone());
        p.start(ask()).unwrap();
        let out = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::VisionDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        })
        .expect("the real backend answered");
        assert_eq!(out.text, "A blue square.");
        assert!(matches!(p.poll(), Poll::Idle), "the end is given once");
        {
            let s = seen.lock().unwrap();
            assert_eq!(s.len(), 1, "one request reached the socket");
            assert!(s[0].1.contains("what colour, secretly") && s[0].1.contains("iVBORw0KGgo"), "the pasted PNG (base64) is in the request body");
        }
        // another person's slot is empty: a sentence, and nothing reaches the socket
        let mut q = build(other.clone(), cat);
        assert!(q.start(ask()).unwrap_err().contains("holds no picture"));
        assert_eq!(seen.lock().unwrap().len(), 1, "nothing was sent for the empty slot");
        let all = lines.lock().unwrap().join("|");
        assert!(all.contains("lab.clipboard one picture") && !all.contains("secretly"), "{all}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F-SDK-9402 (test first): the camera and the screen as sources of a question. One picture is taken when the page asks (the page's click is the person's yes), the red camera
    /// sign is the camera's own (the grab closure holds it), a camera the policy does not allow or a screen nobody answers is a sentence and nothing is sent, the picture is
    /// made small enough (a big screen), the audit line says `lab.camera` or `lab.screen` and `one picture`, never the question, and the clipboard picture stays at the computer.
    #[test]
    fn the_camera_and_the_screen_are_asked_about_one_picture_at_a_time_and_a_refusal_sends_nothing() {
        use iyakki_shared::lab::{CallTrace, VisionAnswer, VisionBackend, VisionRequest};
        use iyakki_ui_sdk::lab::{Catalogue, Job, Kind, LabModel, Poll, Sees, Source, VisionJob};
        struct Eyes(Mutex<Vec<Vec<u8>>>);
        impl VisionBackend for Eyes {
            fn ask(&self, r: &VisionRequest, _c: &std::sync::atomic::AtomicBool, _t: &mut dyn FnMut(&str)) -> (Result<VisionAnswer, String>, CallTrace) {
                self.0.lock().unwrap().push(r.images[0].clone());
                (Ok(VisionAnswer { text: "A room.".into(), tokens: None, streamed: false }), CallTrace::default())
            }
        }
        struct NoDraw;
        impl iyakki_shared::lab::PictureBackend for NoDraw {
            fn draw(&self, _r: &iyakki_ui_sdk::lab::PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
                (Err("not used".into()), Default::default())
            }
        }
        let model = LabModel { provider: "local".into(), kind: Kind::OpenAi, model: "eye".into(), remote: false, place: "this computer", size_gb: None, defaults: None, loaded: true, sees: Sees::Yes, why: "listed".into() };
        let cat = Catalogue { vision: vec![model], ..Default::default() };
        let eyes = Arc::new(Eyes(Mutex::new(vec![])));
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let mut jpeg_like = tiny_skia::Pixmap::new(40, 30).unwrap();
        jpeg_like.fill(tiny_skia::Color::from_rgba8(10, 200, 40, 255));
        let photo = jpeg_like.encode_png().unwrap();
        let grabs = Arc::new(Mutex::new((0usize, 0usize)));
        let (g1, g2, photo2) = (grabs.clone(), grabs.clone(), photo.clone());
        let allowed = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let a2 = allowed.clone();
        let rig = LabRig::new(Arc::new(move || cat.clone()), Arc::new(NoDraw), Arc::new(|| true), Arc::new(|_, _| Ok(Sees::Yes))).with_extras(LabExtras {
            vision: eyes.clone(),
            read_file: Arc::new(|_| Err("no file".into())),
            save_file: Arc::new(|_, _| Err("no".into())),
            copy: Arc::new(|_| Ok(())),
            refresh: Arc::new(|| Ok(String::new())),
            camera: Some(Arc::new(move || {
                g1.lock().unwrap().0 += 1;
                if a2.load(std::sync::atomic::Ordering::SeqCst) { Ok(photo2.clone()) } else { Err("The camera is not allowed for your account.".into()) }
            })),
            // a 4K screen of one colour: it is made smaller before it goes
            screen: Some(Arc::new(move || {
                g2.lock().unwrap().1 += 1;
                Ok((3840, 2160, [30u8, 60, 90, 255].repeat(3840 * 2160)))
            })),
            clipboard_picture: None,
        });
        let mut p = ServicesLab::new(rig, audit);
        let ask = |s: Source| Job::Vision(VisionJob { provider: "local".into(), model: "eye".into(), question: "what is secret here".into(), source: s });
        let wait = |p: &mut ServicesLab| iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::VisionDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        });
        p.start(ask(Source::Camera)).unwrap();
        assert_eq!(wait(&mut p).unwrap().text, "A room.");
        assert_eq!(eyes.0.lock().unwrap()[0], photo, "the camera's picture went as it was");
        p.start(ask(Source::Screen)).unwrap();
        wait(&mut p).unwrap();
        {
            let sent = eyes.0.lock().unwrap();
            assert!(sent[1].starts_with(&[0x89, b'P', b'N', b'G']) && sent[1].len() < MAX_VISION_BYTES, "a png, made small: {} bytes", sent[1].len());
            let (w, h) = iyakki_picdecode::lesson::flat_within(&sent[1], 4096.0, 4096).unwrap().original;
            assert!(w.max(h) <= 1280 && (w as f32 / h as f32 - 16.0 / 9.0).abs() < 0.05, "{w}x{h}");
        }
        assert_eq!(*grabs.lock().unwrap(), (1, 1), "one grab each");
        // a camera that is not allowed: a sentence, nothing sent, no job left over
        allowed.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(p.start(ask(Source::Camera)).unwrap_err().contains("not allowed"));
        assert!(matches!(p.poll(), Poll::Idle));
        assert_eq!(eyes.0.lock().unwrap().len(), 2, "nothing more was sent");
        // the clipboard picture stays at the computer
        assert!(p.start(ask(Source::Clipboard)).unwrap_err().contains("LAB app on the computer"));
        let all = lines.lock().unwrap().join("|");
        assert!(all.contains("lab.camera one picture") && all.contains("lab.screen one picture") && all.contains("lab.vision eye on local") && !all.contains("secret"), "{all}");
    }

    /// F-SDK-9402a (test first, 2026-12-09): the picture the person pasted into the page is a source of a question. The page puts it in the person's own picture slot on their
    /// own paste (never read by the service on its own); asking reads it once as it is, an empty slot is a sentence and nothing is sent, a service that gives no slot says so,
    /// and the audit line says `lab.clipboard one picture`, never the question. Video frames stay at the computer (no frame reader in the tile host). Fakes only.
    #[test]
    fn the_pasted_picture_is_asked_about_and_an_empty_clipboard_sends_nothing() {
        use iyakki_shared::lab::{CallTrace, VisionAnswer, VisionBackend, VisionRequest};
        use iyakki_ui_sdk::lab::{Catalogue, Job, Kind, LabModel, Poll, Sees, Source, VisionJob};
        struct Eyes(Mutex<Vec<Vec<u8>>>);
        impl VisionBackend for Eyes {
            fn ask(&self, r: &VisionRequest, _c: &std::sync::atomic::AtomicBool, _t: &mut dyn FnMut(&str)) -> (Result<VisionAnswer, String>, CallTrace) {
                self.0.lock().unwrap().push(r.images[0].clone());
                (Ok(VisionAnswer { text: "A note.".into(), tokens: None, streamed: false }), CallTrace::default())
            }
        }
        struct NoDraw;
        impl iyakki_shared::lab::PictureBackend for NoDraw {
            fn draw(&self, _r: &iyakki_ui_sdk::lab::PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, iyakki_shared::providers::ImageTrace) {
                (Err("not used".into()), Default::default())
            }
        }
        let model = LabModel { provider: "local".into(), kind: Kind::OpenAi, model: "eye".into(), remote: false, place: "this computer", size_gb: None, defaults: None, loaded: true, sees: Sees::Yes, why: "listed".into() };
        let cat = Catalogue { vision: vec![model], ..Default::default() };
        let eyes = Arc::new(Eyes(Mutex::new(vec![])));
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l2.lock().unwrap().push(format!("{a} {s}")));
        let mut px = tiny_skia::Pixmap::new(20, 20).unwrap();
        px.fill(tiny_skia::Color::from_rgba8(200, 10, 40, 255));
        let pasted = px.encode_png().unwrap();
        let slot = Arc::new(Mutex::new(None::<Vec<u8>>));
        let s2 = slot.clone();
        let rig = LabRig::new(Arc::new(move || cat.clone()), Arc::new(NoDraw), Arc::new(|| true), Arc::new(|_, _| Ok(Sees::Yes))).with_extras(LabExtras {
            vision: eyes.clone(),
            read_file: Arc::new(|_| Err("no file".into())),
            save_file: Arc::new(|_, _| Err("no".into())),
            copy: Arc::new(|_| Ok(())),
            refresh: Arc::new(|| Ok(String::new())),
            camera: None,
            screen: None,
            clipboard_picture: Some(Arc::new(move || s2.lock().unwrap().clone().ok_or_else(|| "The clipboard holds no picture: paste one into the page first.".to_string()))),
        });
        let mut p = ServicesLab::new(rig, audit);
        let ask = || Job::Vision(VisionJob { provider: "local".into(), model: "eye".into(), question: "what is secret here".into(), source: Source::Clipboard });
        // nothing pasted: a sentence, nothing sent, no job left over
        assert!(p.start(ask()).unwrap_err().contains("holds no picture"));
        assert!(matches!(p.poll(), Poll::Idle));
        assert!(eyes.0.lock().unwrap().is_empty());
        // pasted: the model gets the picture as it was
        *slot.lock().unwrap() = Some(pasted.clone());
        p.start(ask()).unwrap();
        let out = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.poll() {
            Poll::VisionDone(r) => Ok(r),
            Poll::Running(_) => Err("running".to_string()),
            other => panic!("{other:?}"),
        });
        assert_eq!(out.unwrap().text, "A note.");
        assert_eq!(eyes.0.lock().unwrap()[0], pasted);
        let all = lines.lock().unwrap().join("|");
        assert!(all.contains("lab.clipboard one picture") && !all.contains("secret"), "{all}");
    }
}
