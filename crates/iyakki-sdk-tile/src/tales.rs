//! TALES in a tile (F-SDK-1103): the SDK's [`TalesPort`] over a tile's one door (`call("tales", method, json)`), and the other side of the same wire, [`serve`], which
//! answers a call from any [`TalesPort`]. The app (`iyakki-app-tales`, feature `tile`) is written only against the port, so in the browser it runs unchanged over
//! [`CoreTales`]; the host checks the manifest's `tales` capability before it forwards anything, the core asks the person where it must and logs the call.
//!
//! The wire is JSON text. A call is the arguments of the method as an object; the answer is an object, or `{"error": sentence}` when the port refused (the sentence is
//! the port's own and reaches the person in words). A host that does not know the domain refuses the call and the port answers with a sentence that says so.
//!
//! * the library: `allowed` -> `{yes}`, `library` -> `{stories:[entry]}`, `open {id}` -> `{entry, story}`, `set_favourite {id, on}`, `delete {id}`, `save {story, opts}` -> `{entry}`,
//!   `pdf {id}` -> `{message}`;
//! * writing: `write_ready`, `write_start {opts}`, `write_state` -> `{state: idle|working|done|failed, story?, failure?}`, `write_stop`;
//! * reading aloud: `sound_output`, `consent` -> `{consent: null | {server, text}}`, `allow_server {server}`, `read_start {text, from}` -> `{n}`, `read_state`
//!   -> `{status: idle|buffering|playing|paused|done|failed, failure?, chunk, chunks, fraction, range}`, `read_pause`, `read_resume`, `read_stop`;
//! * the later additions: `hints {idea}`, `models`, `model`, `set_model {id}`, `prefs`, `set_prefs {autosave, read_when_written}`, `revise {id, request}`, `versions {id}`,
//!   `restore {id, n}` -> `{story}`, `pictures {id}`, `pictures_make {id}` -> `{message}`, `picture_redraw {id, n}` -> `{message}`, `picture_image {id, n}` -> `{picture: null | {format: "rgba", width, height, seq, data}}` (base64 pixels; F-SDK-9994), `audio_play {id}`.
//!
//! A failure sentence of a state travels as `failure`, so it is never taken for a refusal of the call. The story and its options travel as the model crate's own serde shapes. [`serve`] is what a host arm of the `tales` domain calls with the person's port; the tests
//! here run the two ends against each other over the in-memory port.

use iyakki_tile_kit::Source;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::list::{b64_decode, b64_encode};
use iyakki_ui_sdk::tales::{Consent, Hint, Model, PictureInfo, Prefs, ReadState, Reading, Story, StoryEntry, StoryOptions, TalesPort, Version, Writing};
use serde_json::{json, Value};

use crate::ports::Shared;

/// The most characters of a refusal sentence that is passed on.
const SENTENCE_CHARS: usize = 300;
/// What a tile without a host for the domain says.
const GONE: &str = "Tales are not available here.";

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

fn entry_json(e: &StoryEntry) -> Value {
    json!({
        "id": e.id, "title": e.title, "created": e.created, "favourite": e.favourite, "topic": e.topic, "audience": e.audience, "genre": e.genre, "length": e.length,
        "language": e.language, "tone": e.tone, "characters": e.characters, "words": e.words, "has_audio": e.has_audio, "pictures": e.pictures,
    })
}

fn entry_of(v: &Value) -> StoryEntry {
    StoryEntry {
        id: text(v, "id"),
        title: text(v, "title"),
        created: num(v, "created"),
        favourite: flag(v, "favourite"),
        topic: text(v, "topic"),
        audience: text(v, "audience"),
        genre: text(v, "genre"),
        length: text(v, "length"),
        language: text(v, "language"),
        tone: text(v, "tone"),
        characters: text(v, "characters"),
        words: num(v, "words") as usize,
        has_audio: flag(v, "has_audio"),
        pictures: num(v, "pictures") as usize,
    }
}

fn story_of(v: &Value) -> Story {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

fn story_json(s: &Story) -> Value {
    serde_json::to_value(s).unwrap_or(Value::Null)
}

fn reading_key(r: &Reading) -> &'static str {
    match r {
        Reading::Idle => "idle",
        Reading::Buffering => "buffering",
        Reading::Playing => "playing",
        Reading::Paused => "paused",
        Reading::Done => "done",
        Reading::Failed(_) => "failed",
    }
}

fn read_state_json(s: &ReadState) -> Value {
    let failure = if let Reading::Failed(e) = &s.status { e.clone() } else { String::new() };
    json!({"status": reading_key(&s.status), "failure": failure, "chunk": s.chunk, "chunks": s.chunks, "fraction": s.fraction, "range": [s.range.0, s.range.1], "word": s.word.map(|(a, b)| json!([a, b]))})
}

fn read_state_of(v: &Value) -> ReadState {
    let status = match text(v, "status").as_str() {
        "buffering" => Reading::Buffering,
        "playing" => Reading::Playing,
        "paused" => Reading::Paused,
        "done" => Reading::Done,
        "failed" => Reading::Failed(text(v, "failure")),
        _ => Reading::Idle,
    };
    let range = v.get("range").and_then(Value::as_array).map(|r| (r.first().and_then(Value::as_u64).unwrap_or(0) as usize, r.get(1).and_then(Value::as_u64).unwrap_or(0) as usize)).unwrap_or((0, 0));
    let word = v.get("word").and_then(Value::as_array).and_then(|r| Some((r.first()?.as_u64()? as usize, r.get(1)?.as_u64()? as usize))).filter(|(a, b)| a < b);
    ReadState { status, chunk: num(v, "chunk") as usize, chunks: num(v, "chunks") as usize, fraction: v.get("fraction").and_then(Value::as_f64).unwrap_or(0.0) as f32, range, word }
}

fn writing_json(w: &Writing) -> Value {
    match w {
        Writing::Idle => json!({"state": "idle"}),
        Writing::Working(s) => json!({"state": "working", "story": story_json(s)}),
        Writing::Done(s) => json!({"state": "done", "story": story_json(s)}),
        Writing::Failed(e) => json!({"state": "failed", "failure": e}),
    }
}

fn writing_of(v: &Value) -> Writing {
    let story = || story_of(v.get("story").unwrap_or(&Value::Null));
    match text(v, "state").as_str() {
        "working" => Writing::Working(story()),
        "done" => Writing::Done(story()),
        "failed" => Writing::Failed(text(v, "failure")),
        _ => Writing::Idle,
    }
}

// ---------------------------------------------------------------- the tile's side

/// The tales port over the tile's door.
pub struct CoreTales<S: Source>(Shared<S>);

impl<S: Source> CoreTales<S> {
    pub fn new(s: Shared<S>) -> CoreTales<S> {
        CoreTales(s)
    }

    fn ask(&mut self, method: &str, args: Value) -> Result<Value, String> {
        match self.0.call("tales", method, &args) {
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

impl<S: Source> TalesPort for CoreTales<S> {
    fn allowed(&mut self) -> bool {
        self.ask("allowed", json!({})).is_ok_and(|v| flag(&v, "yes"))
    }

    fn library(&mut self) -> Vec<StoryEntry> {
        self.ask("library", json!({})).map(|v| list(&v, "stories").map(entry_of).collect()).unwrap_or_default()
    }

    fn open(&mut self, id: &str) -> Result<(StoryEntry, Story), String> {
        let v = self.ask("open", json!({"id": id}))?;
        Ok((entry_of(v.get("entry").unwrap_or(&Value::Null)), story_of(v.get("story").unwrap_or(&Value::Null))))
    }

    fn set_favourite(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.done("set_favourite", json!({"id": id, "on": on}))
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.done("delete", json!({"id": id}))
    }

    fn save(&mut self, story: &Story, opts: &StoryOptions) -> Result<StoryEntry, String> {
        let v = self.ask("save", json!({"story": story_json(story), "opts": serde_json::to_value(opts).unwrap_or(Value::Null)}))?;
        Ok(entry_of(v.get("entry").unwrap_or(&Value::Null)))
    }

    fn pdf(&mut self, id: &str) -> Result<String, String> {
        self.message("pdf", json!({"id": id}))
    }

    fn write_ready(&mut self) -> Result<(), String> {
        self.done("write_ready", json!({}))
    }

    fn write_start(&mut self, opts: &StoryOptions) -> Result<(), String> {
        self.done("write_start", json!({"opts": serde_json::to_value(opts).unwrap_or(Value::Null)}))
    }

    fn write_state(&mut self) -> Writing {
        match self.ask("write_state", json!({})) {
            Ok(v) => writing_of(&v),
            Err(e) => Writing::Failed(e),
        }
    }

    fn write_stop(&mut self) {
        let _ = self.done("write_stop", json!({}));
    }

    fn sound_output(&mut self) -> Result<(), String> {
        self.done("sound_output", json!({}))
    }

    fn consent(&mut self) -> Option<Consent> {
        let v = self.ask("consent", json!({})).ok()?;
        let c = v.get("consent").filter(|c| c.is_object())?;
        Some(Consent { server: text(c, "server"), text: text(c, "text") })
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        self.done("allow_server", json!({"server": server}))
    }

    fn read_start(&mut self, text: &str, from: usize) -> Result<usize, String> {
        Ok(num(&self.ask("read_start", json!({"text": text, "from": from}))?, "n") as usize)
    }

    fn read_state(&mut self) -> ReadState {
        match self.ask("read_state", json!({})) {
            Ok(v) => read_state_of(&v),
            Err(e) => ReadState { status: Reading::Failed(e), ..ReadState::idle() },
        }
    }

    fn read_pause(&mut self) {
        let _ = self.done("read_pause", json!({}));
    }

    fn read_resume(&mut self) {
        let _ = self.done("read_resume", json!({}));
    }

    fn read_stop(&mut self) {
        let _ = self.done("read_stop", json!({}));
    }

    fn hints(&mut self, idea: &str) -> Vec<Hint> {
        self.ask("hints", json!({"idea": idea})).map(|v| list(&v, "hints").map(|h| Hint { kind: text(h, "kind"), value: text(h, "value"), said: text(h, "said") }).collect()).unwrap_or_default()
    }

    fn models(&mut self) -> Vec<Model> {
        self.ask("models", json!({})).map(|v| list(&v, "models").map(|m| Model { id: text(m, "id"), label: text(m, "label"), agent: flag(m, "agent") }).collect()).unwrap_or_default()
    }

    fn model(&mut self) -> String {
        self.ask("model", json!({})).map(|v| text(&v, "id")).unwrap_or_default()
    }

    fn set_model(&mut self, id: &str) -> Result<(), String> {
        self.done("set_model", json!({"id": id}))
    }

    fn prefs(&mut self) -> Prefs {
        self.ask("prefs", json!({})).map(|v| Prefs { autosave: flag(&v, "autosave"), read_when_written: flag(&v, "read_when_written") }).unwrap_or_default()
    }

    fn set_prefs(&mut self, p: &Prefs) -> Result<(), String> {
        self.done("set_prefs", json!({"autosave": p.autosave, "read_when_written": p.read_when_written}))
    }

    fn revise(&mut self, id: &str, request: &str) -> Result<(), String> {
        self.done("revise", json!({"id": id, "request": request}))
    }

    fn versions(&mut self, id: &str) -> Vec<Version> {
        self.ask("versions", json!({"id": id})).map(|v| list(&v, "versions").map(|r| Version { n: num(r, "n") as usize, request: text(r, "request"), words: num(r, "words") as usize }).collect()).unwrap_or_default()
    }

    fn restore(&mut self, id: &str, n: usize) -> Result<Story, String> {
        let v = self.ask("restore", json!({"id": id, "n": n}))?;
        Ok(story_of(v.get("story").unwrap_or(&Value::Null)))
    }

    fn pictures(&mut self, id: &str) -> Vec<PictureInfo> {
        self.ask("pictures", json!({"id": id})).map(|v| list(&v, "pictures").map(|p| PictureInfo { n: num(p, "n") as usize, caption: text(p, "caption"), state: text(p, "state"), model: text(p, "model") }).collect()).unwrap_or_default()
    }

    fn pictures_make(&mut self, id: &str) -> Result<String, String> {
        self.message("pictures_make", json!({"id": id}))
    }

    fn picture_redraw(&mut self, id: &str, n: usize) -> Result<String, String> {
        self.message("picture_redraw", json!({"id": id, "n": n}))
    }

    fn picture_image(&mut self, id: &str, n: usize) -> Option<Image> {
        let v = self.ask("picture_image", json!({"id": id, "n": n})).ok()?;
        picture_of(v.get("picture")?).ok()
    }

    fn audio_play(&mut self, id: &str) -> Result<(), String> {
        self.done("audio_play", json!({"id": id}))
    }
}

/// F-SDK-9994: the pixels of one picture on the wire: straight RGBA in base64 with its size, the answer of `picture_image`.
fn picture_json(i: &Image) -> Value {
    json!({"format": "rgba", "width": i.width, "height": i.height, "seq": i.seq, "data": b64_encode(&i.data)})
}

/// The pixels back from the wire; bytes that do not fit the size, a format other than RGBA or a picture over the SDK's limit are refused.
fn picture_of(v: &Value) -> Result<Image, String> {
    let data = b64_decode(v.get("data").and_then(Value::as_str).unwrap_or("")).ok_or("The picture was not readable.")?;
    let (w, h) = (num(v, "width"), num(v, "height"));
    if text(v, "format") != "rgba" || w == 0 || h == 0 || w > 8192 || h > 8192 || data.len() as u64 != w * h * 4 {
        return Err("The picture was not readable.".into());
    }
    let img = Image { format: ImageFormat::Rgba, width: w as u32, height: h as u32, seq: num(v, "seq"), data: std::sync::Arc::new(data) };
    img.check().map_err(|_| "The picture was not readable.".to_string())?;
    Ok(img)
}

// ---------------------------------------------------------------- the host's side

/// Answer one call of the `tales` domain from a port: the text is the JSON [`CoreTales`] reads. A call that is not JSON or names no method is an error of the
/// call; a refusal of the port is the answer `{"error": sentence}`.
pub fn serve(port: &mut dyn TalesPort, method: &str, json_args: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(json_args).map_err(|_| "the arguments are not JSON".to_string())?;
    let s = |k: &str| text(&a, k);
    let opts = || -> Result<StoryOptions, String> { serde_json::from_value(a.get("opts").cloned().unwrap_or(Value::Null)).map_err(|_| "those story options are not understood".to_string()) };
    let ok = |r: Result<(), String>| r.map(|()| json!({}));
    let msg = |r: Result<String, String>| r.map(|m| json!({"message": m}));
    let out: Result<Value, String> = match method {
        "allowed" => Ok(json!({"yes": port.allowed()})),
        "library" => Ok(json!({"stories": port.library().iter().map(entry_json).collect::<Vec<_>>()})),
        "open" => port.open(&s("id")).map(|(e, st)| json!({"entry": entry_json(&e), "story": story_json(&st)})),
        "set_favourite" => ok(port.set_favourite(&s("id"), flag(&a, "on"))),
        "delete" => ok(port.delete(&s("id"))),
        "save" => match opts() {
            Ok(o) => port.save(&story_of(a.get("story").unwrap_or(&Value::Null)), &o).map(|e| json!({"entry": entry_json(&e)})),
            Err(e) => Err(e),
        },
        "pdf" => msg(port.pdf(&s("id"))),
        "write_ready" => ok(port.write_ready()),
        "write_start" => match opts() {
            Ok(o) => ok(port.write_start(&o)),
            Err(e) => Err(e),
        },
        "write_state" => Ok(writing_json(&port.write_state())),
        "write_stop" => {
            port.write_stop();
            Ok(json!({}))
        }
        "sound_output" => ok(port.sound_output()),
        "consent" => Ok(json!({"consent": port.consent().map(|c| json!({"server": c.server, "text": c.text}))})),
        "allow_server" => ok(port.allow_server(&s("server"))),
        "read_start" => port.read_start(&s("text"), num(&a, "from") as usize).map(|n| json!({"n": n})),
        "read_state" => Ok(read_state_json(&port.read_state())),
        "read_pause" => {
            port.read_pause();
            Ok(json!({}))
        }
        "read_resume" => {
            port.read_resume();
            Ok(json!({}))
        }
        "read_stop" => {
            port.read_stop();
            Ok(json!({}))
        }
        "hints" => Ok(json!({"hints": port.hints(&s("idea")).iter().map(|h| json!({"kind": h.kind, "value": h.value, "said": h.said})).collect::<Vec<_>>()})),
        "models" => Ok(json!({"models": port.models().iter().map(|m| json!({"id": m.id, "label": m.label, "agent": m.agent})).collect::<Vec<_>>()})),
        "model" => Ok(json!({"id": port.model()})),
        "set_model" => ok(port.set_model(&s("id"))),
        "prefs" => {
            let p = port.prefs();
            Ok(json!({"autosave": p.autosave, "read_when_written": p.read_when_written}))
        }
        "set_prefs" => ok(port.set_prefs(&Prefs { autosave: flag(&a, "autosave"), read_when_written: flag(&a, "read_when_written") })),
        "revise" => ok(port.revise(&s("id"), &s("request"))),
        "versions" => Ok(json!({"versions": port.versions(&s("id")).iter().map(|v| json!({"n": v.n, "request": v.request, "words": v.words})).collect::<Vec<_>>()})),
        "restore" => port.restore(&s("id"), num(&a, "n") as usize).map(|st| json!({"story": story_json(&st)})),
        "pictures" => Ok(json!({"pictures": port.pictures(&s("id")).iter().map(|p| json!({"n": p.n, "caption": p.caption, "state": p.state, "model": p.model})).collect::<Vec<_>>()})),
        "pictures_make" => msg(port.pictures_make(&s("id"))),
        "picture_redraw" => msg(port.picture_redraw(&s("id"), num(&a, "n") as usize)),
        "picture_image" => Ok(json!({"picture": port.picture_image(&s("id"), num(&a, "n") as usize).as_ref().map(picture_json)})),
        "audio_play" => ok(port.audio_play(&s("id"))),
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
    use iyakki_ui_sdk::tales::MemTales;

    /// A host that serves the `tales` domain from an in-memory port and remembers every call.
    struct Host {
        port: MemTales,
        log: Vec<String>,
        mode: &'static str,
    }

    impl Source for Host {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            assert_eq!(domain, "tales");
            self.log.push(method.to_string());
            match self.mode {
                "gone" => Err("unknown service".into()),
                "silent" => Ok(String::new()),
                "garbled" => Ok("this is not json".into()),
                _ => serve(&mut self.port, method, json),
            }
        }
    }

    fn rig(mode: &'static str) -> (CoreTales<Host>, MemTales, Shared<Host>) {
        let mem = MemTales::demo();
        let shared = Shared::new(Host { port: mem.clone(), log: Vec::new(), mode });
        (CoreTales::new(shared.clone()), mem, shared)
    }

    #[test]
    fn the_library_a_story_and_the_choices_come_through_the_wire_as_they_went_in() {
        let (mut p, mut mem, _) = rig("");
        assert!(p.allowed());
        assert_eq!(p.library(), mem.library());
        let first = mem.library()[0].id.clone();
        assert_eq!(p.open(&first).unwrap(), mem.open(&first).unwrap());
        assert_eq!(p.open("zz").unwrap_err(), mem.open("zz").unwrap_err());
        assert_eq!((p.models(), p.model(), p.prefs()), (mem.models(), mem.model(), mem.prefs()));
        assert_eq!(p.hints("a long story for kids in Tamil"), mem.hints("a long story for kids in Tamil"));
        p.set_favourite(&first, true).unwrap();
        assert!(mem.library().iter().any(|e| e.id == first && e.favourite));
        p.set_prefs(&Prefs { autosave: true, read_when_written: false }).unwrap();
        assert!(mem.prefs().autosave);
    }

    #[test]
    fn writing_a_story_saving_it_and_reading_it_aloud_reach_the_port_and_its_state_comes_back() {
        let (mut p, mut mem, shared) = rig("");
        assert!(p.write_ready().is_ok());
        let opts = StoryOptions { topic: "A fox who learns to count".into(), ..StoryOptions::default() };
        p.write_start(&opts).unwrap();
        assert!(mem.calls().iter().any(|c| c.starts_with("write_start")), "{:?}", mem.calls());
        mem.type_out();
        mem.finish_write();
        let Writing::Done(story) = p.write_state() else { panic!("the story is done: {:?}", mem.write_state()) };
        assert_eq!(p.write_state(), mem.write_state());
        let entry = p.save(&story, &opts).unwrap();
        assert!(mem.library().iter().any(|e| e.id == entry.id));
        assert!(!p.pdf(&entry.id).unwrap().is_empty());
        assert!(p.sound_output().is_ok());
        let n = p.read_start("One. Two. Three.", 0).unwrap();
        assert!(n >= 1);
        assert_eq!(p.read_state(), mem.read_state());
        p.read_pause();
        p.read_resume();
        p.read_stop();
        assert_eq!(p.consent(), mem.consent());
        assert!(shared.call("tales", "library", &json!({})).is_ok(), "the host still answers");
    }

    #[test]
    fn a_refusal_comes_back_in_words_and_a_host_that_does_not_know_the_domain_or_answers_badly_gives_a_sentence_not_a_crash() {
        let (mut p, mem, _) = rig("");
        assert_eq!(p.set_model("nope").unwrap_err(), mem.clone().set_model("nope").unwrap_err());
        assert!(p.delete("zz").is_err());
        let (mut gone, _, _) = rig("gone");
        assert_eq!((gone.library().len(), gone.allowed()), (0, false));
        assert_eq!(gone.pdf("x").unwrap_err(), "unknown service");
        let (mut silent, _, _) = rig("silent");
        assert_eq!(silent.pdf("x").unwrap_err(), GONE);
        let (mut garbled, _, _) = rig("garbled");
        assert!(garbled.library().is_empty());
        assert!(matches!(garbled.write_state(), Writing::Failed(_)));
        assert!(matches!(garbled.read_state().status, Reading::Failed(_)));
        let mut m = MemTales::demo();
        assert!(serve(&mut m, "library", "not json").is_err());
        assert!(serve(&mut m, "nonsense", "{}").is_err());
        let bad = serve(&mut m, "write_start", r#"{"opts": 5}"#).unwrap();
        assert!(bad.contains("not understood"), "{bad}");
    }

    // F-SDK-9994 (test first): the picture pixels cross the wire as `picture_image {id, n}` -> `{picture: null | {format, width, height, seq, data}}` (RGBA in base64), the same shape
    // the LAB wire uses. A host that does not know the call (an older one) or sends bytes that do not fit the size gives none, and the page shows the caption line only.
    #[test]
    fn the_pixels_of_a_picture_cross_the_wire_and_an_older_host_or_a_bad_answer_gives_none() {
        let (mut p, mut mem, _) = rig("");
        let id = mem.library()[0].id.clone();
        mem.show_picture_images();
        assert!(p.picture_image(&id, 1).is_none(), "no pictures drawn yet");
        p.pictures_make(&id).unwrap();
        let got = p.picture_image(&id, 1).expect("the pixels of picture 1");
        assert!(Some(got.clone()) == mem.picture_image(&id, 1), "the same pixels as the port gave");
        assert!(got.check().is_ok());
        assert!(p.picture_image(&id, 9).is_none() && p.picture_image("zz", 1).is_none());
        // the page asks once a picture and the host's port was asked the same
        assert!(mem.calls().iter().any(|c| c == &format!("picture_image {id} 1")), "{:?}", mem.calls());
        // an older host does not know the call, a silent or garbled one gives none
        for mode in ["gone", "silent", "garbled"] {
            let (mut q, _, _) = rig(mode);
            assert!(q.picture_image("x", 1).is_none(), "{mode}");
        }
        // pixels that do not fit their size are refused, and a picture over the SDK's limit is too
        let mut m = MemTales::demo();
        m.show_picture_images();
        let id = m.library()[0].id.clone();
        m.pictures_make(&id).unwrap();
        let ok = serve(&mut m, "picture_image", &format!(r#"{{"id":"{id}","n":1}}"#)).unwrap();
        let mut v: Value = serde_json::from_str(&ok).unwrap();
        assert_eq!(v["picture"]["width"], 8);
        v["picture"]["width"] = json!(9);
        assert!(picture_of(&v["picture"]).is_err(), "9x4 does not hold 8x4 pixels");
        assert!(picture_of(&json!({"format": "rgba", "width": 70000, "height": 70000, "seq": 1, "data": ""})).is_err());
    }

    #[test]
    fn every_wire_word_for_a_reading_and_a_writing_state_reads_back_as_itself() {
        for r in [Reading::Idle, Reading::Buffering, Reading::Playing, Reading::Paused, Reading::Done, Reading::Failed("no sound".into())] {
            let s = ReadState { status: r, chunk: 2, chunks: 5, fraction: 0.5, range: (3, 9), word: Some((4, 7)) };
            assert_eq!(read_state_of(&read_state_json(&s)), s);
            let none = ReadState { word: None, ..s };
            assert_eq!(read_state_of(&read_state_json(&none)), none, "no word stays no word");
        }
        // a host that knows nothing of words (an older one) sends none: the sentence only
        assert_eq!(read_state_of(&json!({"status": "playing", "chunk": 1, "chunks": 2, "fraction": 0.1, "range": [0, 5]})).word, None);
        assert_eq!(read_state_of(&json!({"status": "playing", "range": [0, 5], "word": [2, 1]})).word, None, "a backwards word is dropped");
        let st = Story { title: "T".into(), blocks: vec![iyakki_ui_sdk::tales::Block::Heading("H".into()), iyakki_ui_sdk::tales::Block::Para("P".into())], partial: "par".into() };
        for w in [Writing::Idle, Writing::Working(st.clone()), Writing::Done(st), Writing::Failed("stopped".into())] {
            assert_eq!(writing_of(&writing_json(&w)), w);
        }
    }
    // F-SDK-9994 (test-phase 2026-12-08): the pixels on the wire at the edges.
    #[test]
    fn pixels_on_the_wire_survive_every_padding_length_and_a_picture_that_is_not_rgba_or_too_big_is_refused() {
        for len in 0..9usize {
            let bytes: Vec<u8> = (0..len as u8).map(|b| b.wrapping_mul(37).wrapping_add(5)).collect();
            assert_eq!(b64_decode(&b64_encode(&bytes)).as_deref(), Some(&bytes[..]), "{len} bytes");
        }
        let one = Image { format: ImageFormat::Rgba, width: 1, height: 1, seq: 7, data: std::sync::Arc::new(vec![1, 2, 3, 4]) };
        let back = picture_of(&picture_json(&one)).unwrap();
        assert!(back == one && back.seq == 7, "a 1x1 picture comes back as it went");
        let mut v = picture_json(&one);
        v["format"] = json!("rgb");
        assert!(picture_of(&v).is_err(), "only straight RGBA");
        let mut v = picture_json(&one);
        v["data"] = json!("!!not base64!!");
        assert_eq!(picture_of(&v).unwrap_err(), "The picture was not readable.");
        let mut v = picture_json(&one);
        v["height"] = json!(0);
        assert!(picture_of(&v).is_err(), "a picture with no height");
        // 600 x 600 x 4 = 1.44 MB is the right length for its size but over the SDK's image limit
        let big = Image { format: ImageFormat::Rgba, width: 600, height: 600, seq: 1, data: std::sync::Arc::new(vec![0; 600 * 600 * 4]) };
        assert!(picture_of(&picture_json(&big)).is_err(), "over the SDK's image limit");
    }

    #[test]
    fn a_host_that_answers_no_picture_gives_none_and_the_answer_carries_the_pictures_own_number() {
        let (mut p, mut mem, log) = rig("");
        let id = mem.library()[0].id.clone();
        mem.show_picture_images();
        p.pictures_make(&id).unwrap();
        // the wire answer for a picture that is not there is {"picture": null}, not an error
        let none = serve(&mut mem, "picture_image", &format!(r#"{{"id":"{id}","n":99}}"#)).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&none).unwrap()["picture"], Value::Null);
        assert!(p.picture_image(&id, 99).is_none());
        // the picture that is there is asked for by its own number and the host's port saw that call
        let _ = log;
        assert!(p.picture_image(&id, 1).is_some());
        assert!(mem.calls().iter().any(|c| c == &format!("picture_image {id} 1")), "{:?}", mem.calls());
    }

}
