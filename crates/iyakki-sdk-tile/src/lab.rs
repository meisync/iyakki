//! LAB in a tile (F-SDK-1064): the SDK's [`LabPort`] over a tile's one door (`call("lab", method, json)`), and the other side of the same wire, [`serve`], which answers a
//! call from any [`LabPort`]. The app (`iyakki-app-lab`, feature `tile`) is written only against the port, so in the browser it runs unchanged over [`CoreLab`]; the host
//! checks the manifest's `lab` capability before it forwards anything, the core asks the person where it must and logs the call.
//!
//! The wire is JSON text. A call is the arguments of the method as an object; the answer is an object, or `{"error": sentence}` when the port refused (the sentence is the
//! port's own and reaches the person in words; the failure of a job that ended travels as `failure`, so it is never taken for a refusal of the call).
//!
//! * the machine: `catalogue` -> the model lists (the model crate's serde shape), `has_camera` -> `{yes}`, `camera_state` -> `{state}` (ready, none or not_allowed), `check_vision {provider, model}` -> `{sees}`, `consent {provider}`,
//!   `refresh_models` -> `{message}`, `log` -> `{lines}`, `clear_log`, `copy {text}` -> `{message}`, `save_picture {id}` -> `{message}`;
//! * a job: `start {job}` where the job is `{kind: "picture", request}` or `{kind: "vision", provider, model, question, source: {kind: file|camera|screen, path?}}`,
//!   `poll` -> `{state: idle|running|picture|vision, line?, failure?, picture?, vision?}`, `cancel`; the picture is `{id, provider, model, remote, prompt, negative, seed, asked,
//!   size, steps, ms, view: {format, width, height, seq, data}}` with the bytes in base64 (a picture is already made small enough to draw by the port);
//! * video: `start_video {job}`, `poll_video` -> `{state: idle|running|done, line?, failure?, video?}`.
//!
//! [`serve`] is what a host arm of the `lab` domain calls with the person's port; the tests here run the two ends against each other over the in-memory port.

use iyakki_tile_kit::Source as DoorSource;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::lab::{Catalogue, Every, Job, LabPort, PictureOut, PictureRequest, Poll, Sees, Source, VideoJob, VideoOut, VideoPoll, VisionJob, VisionOut};
use iyakki_ui_sdk::list::{b64_decode, b64_encode};
use serde_json::{json, Value};

use crate::ports::Shared;

const SENTENCE_CHARS: usize = 300;
const GONE: &str = "The lab is not available here.";

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}

fn pair(v: &Value, k: &str) -> (u32, u32) {
    let p = v.get(k).and_then(Value::as_array);
    (p.and_then(|a| a.first()).and_then(Value::as_u64).unwrap_or(0) as u32, p.and_then(|a| a.get(1)).and_then(Value::as_u64).unwrap_or(0) as u32)
}

fn source_json(s: &Source) -> Value {
    match s {
        Source::File(p) => json!({"kind": "file", "path": p}),
        Source::Camera => json!({"kind": "camera"}),
        Source::Screen => json!({"kind": "screen"}),
        Source::Clipboard => json!({"kind": "clipboard"}),
    }
}

fn source_of(v: &Value) -> Source {
    match text(v, "kind").as_str() {
        "camera" => Source::Camera,
        "screen" => Source::Screen,
        "clipboard" => Source::Clipboard,
        _ => Source::File(text(v, "path")),
    }
}

fn job_json(j: &Job) -> Value {
    match j {
        Job::Picture(r) => json!({"kind": "picture", "request": serde_json::to_value(r).unwrap_or(Value::Null)}),
        Job::Vision(v) => json!({"kind": "vision", "provider": v.provider, "model": v.model, "question": v.question, "source": source_json(&v.source)}),
    }
}

fn job_of(v: &Value) -> Result<Job, String> {
    match text(v, "kind").as_str() {
        "picture" => serde_json::from_value::<PictureRequest>(v.get("request").cloned().unwrap_or(Value::Null)).map(Job::Picture).map_err(|_| "that picture request is not understood".to_string()),
        "vision" => Ok(Job::Vision(VisionJob { provider: text(v, "provider"), model: text(v, "model"), question: text(v, "question"), source: source_of(v.get("source").unwrap_or(&Value::Null)) })),
        _ => Err("that job is not understood".into()),
    }
}

fn every_json(e: Every) -> Value {
    match e {
        Every::Frames(n) => json!({"frames": n}),
        Every::Seconds(k) => json!({"seconds": k}),
    }
}

fn every_of(v: &Value) -> Every {
    match v.get("seconds").and_then(Value::as_u64) {
        Some(k) => Every::Seconds(k as u32),
        None => Every::Frames(num(v, "frames") as u32),
    }
}

fn video_job_json(j: &VideoJob) -> Value {
    json!({"provider": j.provider, "model": j.model, "question": j.question, "path": j.path, "every": every_json(j.every)})
}

fn video_job_of(v: &Value) -> VideoJob {
    VideoJob { provider: text(v, "provider"), model: text(v, "model"), question: text(v, "question"), path: text(v, "path"), every: every_of(v.get("every").unwrap_or(&Value::Null)) }
}

fn image_json(i: &Image) -> Value {
    json!({"format": i.format.key(), "width": i.width, "height": i.height, "seq": i.seq, "data": b64_encode(&i.data)})
}

fn image_of(v: &Value) -> Result<Image, String> {
    let data = b64_decode(v.get("data").and_then(Value::as_str).unwrap_or("")).ok_or("The picture was not readable.")?;
    let format = if text(v, "format") == "jpeg" { ImageFormat::Jpeg } else { ImageFormat::Rgba };
    let (w, h) = (num(v, "width") as u32, num(v, "height") as u32);
    if format == ImageFormat::Rgba && data.len() as u64 != w as u64 * h as u64 * 4 {
        return Err("The picture was not readable.".into());
    }
    Ok(Image { format, width: w, height: h, seq: num(v, "seq"), data: std::sync::Arc::new(data) })
}

fn picture_json(p: &PictureOut) -> Value {
    json!({
        "id": p.id, "provider": p.provider, "model": p.model, "remote": p.remote, "prompt": p.prompt, "negative": p.negative, "seed": p.seed, "asked": [p.asked.0, p.asked.1],
        "size": [p.size.0, p.size.1], "steps": p.steps, "ms": p.ms, "view": image_json(&p.view),
    })
}

fn picture_of(v: &Value) -> Result<PictureOut, String> {
    Ok(PictureOut {
        id: num(v, "id"),
        provider: text(v, "provider"),
        model: text(v, "model"),
        remote: flag(v, "remote"),
        prompt: text(v, "prompt"),
        negative: text(v, "negative"),
        seed: num(v, "seed"),
        asked: pair(v, "asked"),
        size: pair(v, "size"),
        steps: v.get("steps").and_then(Value::as_u64).map(|n| n as u32),
        ms: num(v, "ms"),
        view: image_of(v.get("view").unwrap_or(&Value::Null))?,
    })
}

fn vision_json(o: &VisionOut) -> Value {
    json!({"provider": o.provider, "model": o.model, "remote": o.remote, "text": o.text, "sent": o.sent, "tokens": o.tokens.map(|t| json!([t.0, t.1])), "ms": o.ms})
}

fn vision_of(v: &Value) -> VisionOut {
    let tokens = v.get("tokens").and_then(Value::as_array).and_then(|t| Some((t.first()?.as_u64()?, t.get(1)?.as_u64()?)));
    VisionOut { provider: text(v, "provider"), model: text(v, "model"), remote: flag(v, "remote"), text: text(v, "text"), sent: text(v, "sent"), tokens, ms: num(v, "ms") }
}

fn video_out_json(o: &VideoOut) -> Value {
    json!({"provider": o.provider, "model": o.model, "remote": o.remote, "frames": o.frames, "answers": o.answers.iter().map(|a| json!([a.0, a.1])).collect::<Vec<_>>(), "ms": o.ms})
}

fn video_out_of(v: &Value) -> VideoOut {
    VideoOut {
        provider: text(v, "provider"),
        model: text(v, "model"),
        remote: flag(v, "remote"),
        frames: num(v, "frames") as usize,
        answers: list(v, "answers").map(|a| (a.get(0).and_then(Value::as_str).unwrap_or("").to_string(), a.get(1).and_then(Value::as_str).unwrap_or("").to_string())).collect(),
        ms: num(v, "ms"),
    }
}

fn poll_json(p: &Poll) -> Value {
    match p {
        Poll::Idle => json!({"state": "idle"}),
        Poll::Running(l) => json!({"state": "running", "line": l}),
        Poll::PictureDone(Ok(o)) => json!({"state": "picture", "picture": picture_json(o)}),
        Poll::PictureDone(Err(e)) => json!({"state": "picture", "failure": e}),
        Poll::VisionDone(Ok(o)) => json!({"state": "vision", "vision": vision_json(o)}),
        Poll::VisionDone(Err(e)) => json!({"state": "vision", "failure": e}),
    }
}

fn poll_of(v: &Value) -> Poll {
    let failure = || v.get("failure").and_then(Value::as_str).map(str::to_string);
    match text(v, "state").as_str() {
        "running" => Poll::Running(text(v, "line")),
        "picture" => Poll::PictureDone(match failure() {
            Some(e) => Err(e),
            None => picture_of(v.get("picture").unwrap_or(&Value::Null)),
        }),
        "vision" => Poll::VisionDone(match failure() {
            Some(e) => Err(e),
            None => Ok(vision_of(v.get("vision").unwrap_or(&Value::Null))),
        }),
        _ => Poll::Idle,
    }
}

fn video_poll_json(p: &VideoPoll) -> Value {
    match p {
        VideoPoll::Idle => json!({"state": "idle"}),
        VideoPoll::Running(l) => json!({"state": "running", "line": l}),
        VideoPoll::Done(Ok(o)) => json!({"state": "done", "video": video_out_json(o)}),
        VideoPoll::Done(Err(e)) => json!({"state": "done", "failure": e}),
    }
}

fn video_poll_of(v: &Value) -> VideoPoll {
    match text(v, "state").as_str() {
        "running" => VideoPoll::Running(text(v, "line")),
        "done" => VideoPoll::Done(match v.get("failure").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(video_out_of(v.get("video").unwrap_or(&Value::Null))),
        }),
        _ => VideoPoll::Idle,
    }
}

fn sees_json(s: Sees) -> Value {
    serde_json::to_value(s).unwrap_or(Value::Null)
}

// ---------------------------------------------------------------- the tile's side

/// The lab port over the tile's door.
pub struct CoreLab<S: DoorSource>(Shared<S>, Option<Box<dyn iyakki_ui_sdk::files::FilesPort>>);

impl<S: DoorSource> CoreLab<S> {
    pub fn new(s: Shared<S>) -> CoreLab<S> {
        CoreLab(s, None)
    }

    /// Give the port the person's files (the `home` domain), so the app can open its Browse chooser for the picture and video file. Without it the app says
    /// browsing is not available and the path is typed.
    pub fn with_files(mut self, files: Box<dyn iyakki_ui_sdk::files::FilesPort>) -> CoreLab<S> {
        self.1 = Some(files);
        self
    }

    fn ask(&mut self, method: &str, args: Value) -> Result<Value, String> {
        match self.0.call("lab", method, &args) {
            Ok(Value::Null) => Err(GONE.into()),
            Ok(v) => match v.get("error").and_then(Value::as_str) {
                Some(e) => Err(e.chars().take(SENTENCE_CHARS).collect()),
                None => Ok(v),
            },
            Err(e) if e.trim().is_empty() => Err(GONE.into()),
            Err(e) => Err(e.chars().take(SENTENCE_CHARS).collect()),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.ask(method, args).map(|_| ())
    }

    fn message(&mut self, method: &str, args: Value) -> Result<String, String> {
        Ok(text(&self.ask(method, args)?, "message"))
    }
}

impl<S: DoorSource> LabPort for CoreLab<S> {
    fn files(&mut self) -> Option<&mut dyn iyakki_ui_sdk::files::FilesPort> {
        match self.1.as_mut() {
            Some(f) => Some(f.as_mut()),
            None => None,
        }
    }

    fn catalogue(&mut self) -> Catalogue {
        self.ask("catalogue", json!({})).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    fn has_camera(&mut self) -> bool {
        self.ask("has_camera", json!({})).is_ok_and(|v| flag(&v, "yes"))
    }

    fn camera_state(&mut self) -> iyakki_ui_sdk::lab::CameraState {
        use iyakki_ui_sdk::lab::CameraState;
        // an older core answers only `has_camera`: the answer then is the plain yes or no
        match self.ask("camera_state", json!({})).ok().and_then(|v| v.get("state").and_then(Value::as_str).map(str::to_string)).as_deref() {
            Some("ready") => CameraState::Ready,
            Some("not_allowed") => CameraState::NotAllowed,
            Some(_) => CameraState::NoCamera,
            None => if self.has_camera() { CameraState::Ready } else { CameraState::NoCamera },
        }
    }

    fn check_vision(&mut self, provider: &str, model: &str) -> Result<Sees, String> {
        let v = self.ask("check_vision", json!({"provider": provider, "model": model}))?;
        serde_json::from_value(v.get("sees").cloned().unwrap_or(Value::Null)).map_err(|_| "The answer was not readable.".to_string())
    }

    fn consent(&mut self, provider: &str) {
        let _ = self.done("consent", json!({"provider": provider}));
    }

    fn start(&mut self, job: Job) -> Result<(), String> {
        self.done("start", json!({"job": job_json(&job)}))
    }

    fn poll(&mut self) -> Poll {
        match self.ask("poll", json!({})) {
            Ok(v) => poll_of(&v),
            Err(e) => Poll::Running(e),
        }
    }

    fn cancel(&mut self) {
        let _ = self.done("cancel", json!({}));
    }

    fn save_picture(&mut self, id: u64) -> Result<String, String> {
        self.message("save_picture", json!({"id": id}))
    }

    fn refresh_models(&mut self) -> Result<String, String> {
        self.message("refresh_models", json!({}))
    }

    fn log(&mut self) -> Vec<String> {
        self.ask("log", json!({})).map(|v| list(&v, "lines").filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default()
    }

    fn start_video(&mut self, job: &VideoJob) -> Result<(), String> {
        self.done("start_video", json!({"job": video_job_json(job)}))
    }

    fn poll_video(&mut self) -> VideoPoll {
        match self.ask("poll_video", json!({})) {
            Ok(v) => video_poll_of(&v),
            Err(e) => VideoPoll::Done(Err(e)),
        }
    }

    fn copy(&mut self, text: &str) -> Result<String, String> {
        self.message("copy", json!({"text": text}))
    }

    fn clear_log(&mut self) -> Result<(), String> {
        self.done("clear_log", json!({}))
    }
}

// ---------------------------------------------------------------- the host's side

/// Answer one call of the `lab` domain from a port: the text is the JSON [`CoreLab`] reads. A call that is not JSON or names no method is an error of the call; a
/// refusal of the port is the answer `{"error": sentence}`.
pub fn serve(port: &mut dyn LabPort, method: &str, json_args: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(json_args).map_err(|_| "the arguments are not JSON".to_string())?;
    let s = |k: &str| text(&a, k);
    let ok = |r: Result<(), String>| r.map(|()| json!({}));
    let msg = |r: Result<String, String>| r.map(|m| json!({"message": m}));
    let out: Result<Value, String> = match method {
        "catalogue" => Ok(serde_json::to_value(port.catalogue()).unwrap_or(Value::Null)),
        "has_camera" => Ok(json!({"yes": port.has_camera()})),
        "camera_state" => Ok(json!({"state": match port.camera_state() {
            iyakki_ui_sdk::lab::CameraState::Ready => "ready",
            iyakki_ui_sdk::lab::CameraState::NoCamera => "none",
            iyakki_ui_sdk::lab::CameraState::NotAllowed => "not_allowed",
        }})),
        "check_vision" => port.check_vision(&s("provider"), &s("model")).map(|x| json!({"sees": sees_json(x)})),
        "consent" => {
            port.consent(&s("provider"));
            Ok(json!({}))
        }
        "start" => match job_of(a.get("job").unwrap_or(&Value::Null)) {
            Ok(j) => ok(port.start(j)),
            Err(e) => Err(e),
        },
        "poll" => Ok(poll_json(&port.poll())),
        "cancel" => {
            port.cancel();
            Ok(json!({}))
        }
        "save_picture" => msg(port.save_picture(num(&a, "id"))),
        "refresh_models" => msg(port.refresh_models()),
        "log" => Ok(json!({"lines": port.log()})),
        "start_video" => ok(port.start_video(&video_job_of(a.get("job").unwrap_or(&Value::Null)))),
        "poll_video" => Ok(video_poll_json(&port.poll_video())),
        "copy" => msg(port.copy(&s("text"))),
        "clear_log" => ok(port.clear_log()),
        _ => return Err("unknown method".into()),
    };
    Ok(match out {
        Ok(v) => v.to_string(),
        Err(e) => json!({"error": e}).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::lab::MemLab;

    struct Host {
        port: MemLab,
        log: Vec<String>,
        mode: &'static str,
    }

    impl DoorSource for Host {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            assert_eq!(domain, "lab");
            self.log.push(method.to_string());
            match self.mode {
                "gone" => Err("unknown service".into()),
                "silent" => Ok(String::new()),
                "garbled" => Ok("this is not json".into()),
                _ => serve(&mut self.port, method, json),
            }
        }
    }

    fn rig(mode: &'static str) -> (CoreLab<Host>, MemLab) {
        let mem = MemLab::demo();
        let shared = Shared::new(Host { port: mem.clone(), log: Vec::new(), mode });
        (CoreLab::new(shared), mem)
    }

    fn request(mem: &mut MemLab) -> PictureRequest {
        let c = mem.catalogue();
        let m = c.pictures.first().expect("a picture model").clone();
        PictureRequest { provider: m.provider.clone(), model: m.model.clone(), prompt: "a lighthouse at dusk".into(), negative: None, width: 64, height: 48, steps: None, seed: 7 }
    }

    #[test]
    fn the_models_the_camera_and_the_vision_check_come_through_the_wire_as_they_went_in() {
        let (mut p, mut mem) = rig("");
        assert_eq!(p.catalogue(), mem.catalogue());
        assert_eq!(p.has_camera(), mem.has_camera());
        mem.set_camera_state(iyakki_ui_sdk::lab::CameraState::NotAllowed);
        assert_eq!(p.camera_state(), iyakki_ui_sdk::lab::CameraState::NotAllowed, "the reason crosses the door");
        let first = mem.catalogue().vision[0].clone();
        assert_eq!(p.check_vision(&first.provider, &first.model), mem.check_vision(&first.provider, &first.model));
        p.consent("remote");
        assert!(mem.calls().iter().any(|c| c.contains("consent")), "{:?}", mem.calls());
        assert_eq!(p.log(), mem.log());
    }

    #[test]
    fn a_picture_job_runs_through_the_wire_and_the_picture_arrives_with_its_bytes_and_a_vision_answer_with_its_tokens() {
        let (mut p, mut mem) = rig("");
        let req = request(&mut mem);
        p.start(Job::Picture(req.clone())).unwrap();
        let mut done = None;
        for _ in 0..20 {
            match p.poll() {
                Poll::PictureDone(r) => {
                    done = Some(r);
                    break;
                }
                Poll::Running(_) | Poll::Idle => {}
                other => panic!("{other:?}"),
            }
        }
        let out = done.expect("the picture job ends").expect("a picture");
        assert_eq!((out.prompt.as_str(), out.seed), ("a lighthouse at dusk", 7));
        assert!(out.view.width > 0 && out.view.data.len() as u32 == out.view.width * out.view.height * 4, "the picture's bytes are whole");
        assert_eq!(p.poll(), Poll::Idle, "the end of a job is given once");
        assert!(p.save_picture(out.id).is_ok());
        // a vision question
        let v = VisionJob { provider: req.provider.clone(), model: req.model.clone(), question: "What is it?".into(), source: Source::File("a.png".into()) };
        p.start(Job::Vision(v)).unwrap();
        let mut ans = None;
        for _ in 0..20 {
            if let Poll::VisionDone(r) = p.poll() {
                ans = Some(r);
                break;
            }
        }
        let ans = ans.expect("the vision job ends").expect("an answer");
        assert!(ans.text.contains("bar chart") && ans.model == req.model, "{ans:?}");
    }

    #[test]
    fn a_refusal_and_a_failed_job_come_back_in_words_and_a_host_that_does_not_know_the_domain_gives_a_sentence_not_a_crash() {
        let (mut p, mem) = rig("");
        mem.set_down(Some("the picture server is down"));
        let mut m2 = mem.clone();
        let req = request(&mut m2);
        assert_eq!(p.start(Job::Picture(req)).unwrap_err(), "the picture server is down");
        let (mut gone, _) = rig("gone");
        assert_eq!((gone.catalogue(), gone.has_camera()), (Catalogue::default(), false));
        assert_eq!(gone.refresh_models().unwrap_err(), "unknown service");
        let (mut silent, _) = rig("silent");
        assert_eq!(silent.refresh_models().unwrap_err(), GONE);
        let (mut garbled, _) = rig("garbled");
        assert!(garbled.log().is_empty());
        assert!(matches!(garbled.poll(), Poll::Running(_)));
        let mut m = MemLab::demo();
        assert!(serve(&mut m, "log", "not json").is_err());
        assert!(serve(&mut m, "nonsense", "{}").is_err());
        assert!(serve(&mut m, "start", r#"{"job": {"kind": "what"}}"#).unwrap().contains("not understood"));
    }

    #[test]
    fn a_video_job_a_copy_and_the_log_clear_reach_the_port_and_every_wire_word_of_a_poll_reads_back_as_itself() {
        let (mut p, mem) = rig("");
        let j = VideoJob { provider: "p".into(), model: "m".into(), question: "q".into(), path: "v.mp4".into(), every: Every::Seconds(2) };
        assert_eq!(video_job_of(&video_job_json(&j)), j);
        let j2 = VideoJob { every: Every::Frames(5), ..j };
        assert_eq!(video_job_of(&video_job_json(&j2)), j2);
        for v in [VideoPoll::Idle, VideoPoll::Running("frame 2".into()), VideoPoll::Done(Err("no ffmpeg".into())), VideoPoll::Done(Ok(VideoOut { provider: "p".into(), model: "m".into(), remote: true, frames: 2, answers: vec![("0:01".into(), "a".into())], ms: 9 }))] {
            assert_eq!(video_poll_of(&video_poll_json(&v)), v);
        }
        for pl in [Poll::Idle, Poll::Running("x".into()), Poll::PictureDone(Err("no".into())), Poll::VisionDone(Err("no".into())), Poll::VisionDone(Ok(VisionOut { provider: "p".into(), model: "m".into(), remote: false, text: "a cat".into(), sent: "Sending".into(), tokens: Some((3, 4)), ms: 5 }))] {
            assert_eq!(poll_of(&poll_json(&pl)), pl);
        }
        assert_eq!(p.copy("hello").unwrap(), "Copied.");
        assert_eq!(mem.copied(), ["hello"]);
        p.start_video(&j2).unwrap();
        let mut end = None;
        for _ in 0..20 {
            if let VideoPoll::Done(r) = p.poll_video() {
                end = Some(r);
                break;
            }
        }
        assert!(end.expect("the video job ends").is_ok());
        p.clear_log().unwrap();
        assert!(p.log().is_empty());
    }

    #[test]
    fn a_picture_whose_bytes_do_not_fit_its_size_is_never_handed_on() {
        let mut v = image_json(&iyakki_ui_sdk::lab::sample_image(4, 3, 1, 0));
        assert!(image_of(&v).is_ok());
        v["width"] = json!(40);
        assert!(image_of(&v).is_err());
        v["data"] = json!("!!!not base64!!!");
        assert!(image_of(&v).is_err());
    }
}
