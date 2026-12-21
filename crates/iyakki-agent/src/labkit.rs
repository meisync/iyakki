//! The agent-side parts of the LAB (F-SPLIT-03): the catalogue read from the services, the backends over `Services` and the ffmpeg
//! frame source. The rest of the lab (models, caps, log, frame maths, entries) is `iyakki_shared::lab`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::io::Read;

use iyakki_shared::lab::*;
use iyakki_shared::lemonade::ModelType;
use iyakki_shared::chat::Message;
use iyakki_shared::providers::Kind;
use iyakki_shared::piclog;
use iyakki_shared::providers::{ImageParams, ImageTrace};
use crate::services::Services;

/// Read the catalogue from the settings (the saved lists and the last typed Lemonade list); it never waits on the network.
pub fn catalogue(svc: &Services) -> Catalogue {
    let providers: Vec<crate::providers::ProviderCfg> = svc.settings.lock().unwrap_or_else(|e| e.into_inner()).get().providers.iter().filter(|p| p.enabled).cloned().collect();
    let mut c = Catalogue::default();
    for p in providers {
        let (remote, place) = p.base().map(|b| place_of(&b)).unwrap_or((false, "this computer"));
        let mk = |model: &str, sees: Sees, why: &str| LabModel { provider: p.id.clone(), kind: p.kind, model: model.to_string(), remote, place, size_gb: None, defaults: None, loaded: false, sees, why: why.to_string() };
        if p.kind == Kind::Lemonade {
            for m in svc.lemonade_cached(&p.id) {
                if !m.downloaded {
                    if m.kind == ModelType::Image {
                        c.pictures_not_downloaded += 1;
                    }
                    continue;
                }
                let mut e = mk(&m.id, Sees::Yes, "");
                (e.size_gb, e.defaults, e.loaded) = (m.size_gb, m.image_defaults, m.loaded);
                if is_video_model(&m.labels, &m.recipe) {
                    e.why = "listed with a video label".into();
                    c.video.push(e);
                    continue;
                }
                match m.kind {
                    ModelType::Image => {
                        e.why = "the server's list says it draws pictures".into();
                        c.pictures.push(e);
                    }
                    ModelType::Vision => {
                        e.why = "the server's list labels it vision".into();
                        c.vision.push(e);
                    }
                    ModelType::Chat => {
                        e.sees = Sees::Unknown;
                        e.why = "a chat model".into();
                        c.chat_other.push(e);
                    }
                    _ => {}
                }
            }
            continue;
        }
        for m in &p.models {
            if crate::models::is_image_model(m) {
                c.pictures.push(mk(m, Sees::Yes, "the name says it draws pictures"));
            } else if not_a_chat_model(m) {
                continue;
            } else if crate::providers::model_sees_pictures(m) {
                c.vision.push(mk(m, Sees::Yes, "the name says it sees pictures"));
            } else {
                c.chat_other.push(mk(m, Sees::Unknown, "a chat model"));
            }
        }
    }
    let order = |v: &mut Vec<LabModel>| v.sort_by(|a, b| (a.remote, &a.provider, a.model.to_ascii_lowercase()).cmp(&(b.remote, &b.provider, b.model.to_ascii_lowercase())));
    order(&mut c.pictures);
    order(&mut c.vision);
    order(&mut c.chat_other);
    order(&mut c.video);
    // lane labfix: the person's vision model (Settings -> Models) is the Lab's default, else the chat model when it sees pictures; the Lab never picks the local one by habit
    let (setting, chat) = {
        let g = svc.settings.lock().unwrap_or_else(|e| e.into_inner());
        (g.get().vision.clone(), g.get().chat.clone())
    };
    c.choose_vision_default(setting.map(|s| (s.provider, s.model)), chat.map(|s| (s.provider, s.model)), &|m| crate::providers::model_sees_pictures(m));
    c
}

/// Can this model take pictures at all? `Err` says why not (an image, speech, embedding or reranking model); `Ok` says how sure.
pub fn check_vision_model(c: &Catalogue, svc: &Services, provider: &str, model: &str) -> Result<Sees, String> {
    if let Some(m) = c.vision.iter().find(|m| m.provider == provider && m.model == model) {
        return Ok(m.sees);
    }
    if c.pictures.iter().any(|m| m.provider == provider && m.model == model) || crate::models::is_image_model(model) {
        return Err(format!("{model} draws pictures from text; it cannot look at one. Pick a vision model."));
    }
    if let Some(m) = svc.lemonade_model(provider, model) {
        if !m.kind.chats() {
            return Err(format!("{model} is a {} model, not a chat model; it cannot answer questions about a picture.", m.kind.label().to_ascii_lowercase()));
        }
    }
    if not_a_chat_model(model) {
        return Err(format!("{model} is not a chat model; it cannot answer questions about a picture."));
    }
    Ok(Sees::Unknown)
}

/// The real backends: pictures and questions go through the providers set up in Settings.
pub struct ServicesBackend(pub Arc<Services>);

impl PictureBackend for ServicesBackend {
    fn draw(&self, r: &PictureRequest) -> (Result<(Vec<u8>, &'static str), String>, ImageTrace) {
        let p = ImageParams { seed: Some(r.seed), negative: r.negative.clone().filter(|n| !n.is_empty()), steps: r.steps, size: Some((r.width, r.height)), ..Default::default() };
        let (res, trace) = self.0.generate_image_traced(Some((&r.provider, &r.model)), &r.prompt, &format!("{}x{}", r.width, r.height), &p);
        (res.map(|(_, _, b, ext)| (b, ext)), trace)
    }
}

impl VisionBackend for ServicesBackend {
    fn ask(&self, r: &VisionRequest, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> (Result<VisionAnswer, String>, CallTrace) {
        let mut t = CallTrace { request_bytes: r.images.iter().map(|i| i.len() as u64).sum::<u64>() + r.question.len() as u64, ..Default::default() };
        let client = match self.0.client_for(&r.provider, false) {
            Ok(c) => c,
            Err(e) => {
                t.error = e.clone();
                return (Err(e), t);
            }
        };
        let secrets = client.headers().map(|h| piclog::secret_values(&h)).unwrap_or_default();
        let msgs = vec![Message::user_with_images(r.question.clone(), r.images.clone())];
        let streamer = self.0.chat_streamer();
        let started = Instant::now();
        let mut got = false;
        let out = match &streamer {
            Some(s) => client.chat_turn_stream(&r.model, &msgs, &[], s.as_ref(), &mut |piece| {
                if !piece.is_empty() {
                    got = true;
                    on_text(piece);
                }
                !cancel.load(Ordering::SeqCst)
            }),
            None => {
                t.notes.push("answer arrived in one piece (no streaming connection)".into());
                client.chat_turn(&r.model, &msgs, &[])
            }
        };
        t.ms = started.elapsed().as_millis() as u64;
        let tokens = crate::providers::reported_usage();
        match out {
            Ok(turn) => {
                if cancel.load(Ordering::SeqCst) {
                    t.error = "cancelled".into();
                    return (Err("cancelled".into()), t);
                }
                t.status = Some(200);
                t.response_bytes = turn.text.len() as u64;
                if turn.text.trim().is_empty() {
                    t.error = "the model returned no text".into();
                    return (Err("the model returned no text (a model that cannot take pictures sometimes does this)".into()), t);
                }
                (Ok(VisionAnswer { text: turn.text, tokens, streamed: streamer.is_some() && got }), t)
            }
            Err(e) => {
                let e = piclog::scrub(&e, &secrets);
                t.status = status_of(&e);
                t.error = e.clone();
                (Err(cannot_see_message(&r.model, &e).unwrap_or(e)), t)
            }
        }
    }
}

/// `ffmpeg` from the catalogue or the system (the same program the MEDIA player uses); absent when it is not installed.
pub struct Ffmpeg;

impl FrameSource for Ffmpeg {
    fn available(&self) -> Result<(), String> {
        if crate::player::available() { Ok(()) } else { Err(NO_FFMPEG.to_string()) }
    }

    fn info(&self, file: &str) -> Result<VideoInfo, String> {
        let cfg = crate::player::Config::system().ok_or_else(|| NO_FFMPEG.to_string())?;
        let i = crate::player::probe(&cfg, file)?;
        let v = i.video.ok_or("that file has no picture stream (it may be only sound)")?;
        let duration = i.duration.ok_or("ffmpeg could not tell how long the video is")?;
        Ok(VideoInfo { duration, size: (v.w, v.h) })
    }

    fn frame_rgba(&self, file: &str, t: f64, size: (u32, u32), cancel: &Arc<AtomicBool>) -> Result<Vec<u8>, String> {
        use iyakki_core_local::starters_launch::{Launch, Stream};
        let cfg = crate::player::Config::system().ok_or_else(|| NO_FFMPEG.to_string())?;
        let want = size.0 as usize * size.1 as usize * 4;
        let mut child = Launch::new(&cfg.ffmpeg)
            .args(frame_args(file, t, size.0, size.1))
            .own_group()
            .stdin(Stream::Null)
            .stdout(Stream::Piped)
            .stderr(Stream::Null)
            .spawn()
            .map_err(|e| format!("could not start ffmpeg: {e}"))?;
        let pid = child.id() as i32;
        let done = Arc::new(AtomicBool::new(false));
        // a watchdog: stops ffmpeg when the time is up or the person cancelled
        let (d2, c2) = (done.clone(), cancel.clone());
        let started = Instant::now();
        let guard = std::thread::spawn(move || {
            while !d2.load(Ordering::SeqCst) {
                if started.elapsed() > Duration::from_secs(FFMPEG_SECS) || c2.load(Ordering::SeqCst) {
                    // SAFETY: kill(2) on the process group of the child this call started
                    unsafe { libc::kill(-pid, libc::SIGKILL) };
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut out = child.stdout.take().ok_or("no output from ffmpeg")?;
        let mut buf = Vec::with_capacity(want);
        let mut chunk = [0u8; 65536];
        while buf.len() < want {
            match out.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n.min(want - buf.len())]),
            }
        }
        done.store(true, Ordering::SeqCst);
        // SAFETY: as above (a process group that has already ended is not an error here)
        unsafe { libc::kill(-pid, libc::SIGKILL) };
        let _ = child.wait();
        let _ = guard.join();
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".into());
        }
        if buf.len() != want {
            return Err(format!("ffmpeg gave no picture at {} (the video may end sooner, or the file is damaged)", clock_text(t)));
        }
        Ok(buf)
    }
}


#[cfg(test)]
mod real_settings_tests {
    use super::*;
    use crate::lemonade::{Model, ModelType};
    use crate::providers::ProviderCfg;
    use crate::settings::ModelChoice;

    struct Dead;
    impl iyakki_proxy::Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    fn open(dir: &std::path::Path) -> Arc<Services> {
        Services::open(&dir.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap()
    }

    fn lem(id: &str, kind: ModelType) -> Model {
        Model { id: id.into(), kind, recipe: String::new(), checkpoint: String::new(), labels: if kind == ModelType::Vision { vec!["vision".into()] } else { vec![] }, downloaded: true, loaded: false, suggested: false, size_gb: Some(3.0), image_defaults: None }
    }

    /// KI-39802 on the real settings store: the vision model the person set is written to the settings file on disk, the services are opened again
    /// from that folder (a restart) and `labkit::catalogue` reads it back as the Lab's default, not the chat model's local one.
    #[test]
    fn the_catalogue_names_the_vision_model_saved_in_the_settings_file_after_a_reopen() {
        let dir = std::env::temp_dir().join(format!("iyakki-labkit-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let s = open(&dir);
            for (id, base, models) in [("lemonade-local", "http://127.0.0.1:39811", vec![lem("Gemma-3-4b-it-GGUF", ModelType::Vision)]), ("lemonade", "http://192.168.50.68:39812", vec![lem("Gemma-4-E2B-it-GGUF", ModelType::Vision)])] {
                let mut p = ProviderCfg::new(id, Kind::Lemonade);
                p.base_url = Some(base.into());
                crate::lemonade::remember(&crate::lemonade::api_base(base), &models);
                s.settings.lock().unwrap().upsert_provider(p).unwrap();
            }
            s.settings.lock().unwrap().update(|x| {
                x.chat = Some(ModelChoice { provider: "lemonade-local".into(), model: "Gemma-3-4b-it-GGUF".into() });
                x.vision = Some(ModelChoice { provider: "lemonade".into(), model: "Gemma-4-E2B-it-GGUF".into() });
            }).unwrap();
        }
        assert!(std::fs::read_dir(&dir).unwrap().count() > 0, "the settings were written under the test folder");
        let s = open(&dir);
        let c = catalogue(&s);
        assert_eq!(c.vision_default, Some(("lemonade".to_string(), "Gemma-4-E2B-it-GGUF".to_string())), "the person's vision setting is the Lab default");
        // the setting removed on disk: the chat model sees pictures, so it is the fallback
        s.settings.lock().unwrap().update(|x| x.vision = None).unwrap();
        let c = catalogue(&s);
        assert_eq!(c.vision_default, Some(("lemonade-local".to_string(), "Gemma-3-4b-it-GGUF".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
