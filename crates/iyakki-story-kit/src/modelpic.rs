//! Drawing the pictures of a story with a picture model of the machine (F-SDK-9946, F-SDK-9400), shared by the shell's TALES port and the browser tile's TALES port.
//!
//! One scene at a time: the writing model gives a short visual brief of the scene (only the scene's words go to it; when it cannot, the scene's own text is the brief),
//! the brief is built into the prompt the picture model's family reads, a [`PictureMaker`] asks the picture model (prompt and size only: the story never goes there) and
//! the bytes are judged by their first bytes, never by their claimed type (size caps, a real decode, metadata stripped). A scene the picture model cannot draw is drawn by the
//! built-in cartoon and the reason comes back, so the person is told which way each picture was made. To remove: this file and its two callers (the ports then draw with the
//! cartoon only, as before).

use iyakki_chat_model::ChatBackend;
use iyakki_provider_kind::ImageParams;
use iyakki_scene::CharacterSheet;
use iyakki_story_model::{Scene, StoredPic, Story, StoryOptions};

use crate::storyillus as illus;

/// What asks a picture model for one picture: the models the machine offers and the call. The real one is the core's; tests give a made-up one.
pub trait PictureMaker: Send + Sync {
    /// The models that draw pictures, as (provider, model); the first is used.
    fn models(&self) -> Vec<(String, String)>;
    /// Ask `model` (provider, model) for one picture; the bytes and the time it took in milliseconds.
    fn make(&self, model: (&str, &str), prompt: &str, size: &str, params: &ImageParams) -> Result<(Vec<u8>, u64), String>;
}

/// One scene drawn by the picture model `model`.
pub fn draw_scene_model(chat: &dyn ChatBackend, story: &Story, opts: &StoryOptions, sheet: &CharacterSheet, sc: &Scene, model: &(String, String), maker: &dyn PictureMaker) -> Result<StoredPic, String> {
    let family = illus::Family::of(&model.1);
    let brief = chat.complete(&illus::visual_messages_for(&story.title, opts, sc, sheet, "", Some(family))).ok().and_then(|t| illus::clean_description(&t));
    let desc: String = brief.unwrap_or_else(|| sc.text.chars().take(300).collect());
    let built = illus::compose(opts, sc, Some(&desc), sheet, "", Some(family));
    let (fw, fh) = family.fallback_size();
    let params = ImageParams { negative: illus::API_TAKES_NEGATIVE_PROMPT.then(|| built.negative.clone()), ..Default::default() };
    let (bytes, ms) = maker.make((model.0.as_str(), model.1.as_str()), &built.prompt, &format!("{fw}x{fh}"), &params)?;
    let found = iyakki_scene::reply::validate(bytes, false, "the picture model")?;
    let size = iyakki_scene::reply::dimensions(&found.bytes, found.ext).map(|(w, h)| format!("{w}x{h}")).unwrap_or_default();
    Ok(StoredPic {
        scene_text: sc.text.clone(),
        unit: sc.place_before,
        title: sc.title.clone(),
        prompt: built.prompt,
        style: opts.style.id().to_string(),
        mode: "image".into(),
        ext: found.ext.to_string(),
        bytes: found.bytes,
        source: model.1.clone(),
        size,
        variants: Vec::new(),
        look: opts.pic.look.id().to_string(),
        seed: None,
        provider: model.0.clone(),
        model: model.1.clone(),
        ms,
    })
}

/// One scene as a kept picture: by the picture model when `model` is given, and by the built-in cartoon when there is none or the model could not (then the reason comes
/// back too). `opts` are the options of the cartoon (the drawing mode is the cartoon's).
pub fn draw_one(chat: &dyn ChatBackend, story: &Story, opts: &StoryOptions, sheet: &CharacterSheet, sc: &Scene, model: Option<(&(String, String), &dyn PictureMaker)>) -> Result<(StoredPic, Option<String>), String> {
    let text = story.units().join("\n\n");
    let cartoon = || -> Result<StoredPic, String> {
        let d = iyakki_scene::draw_picture(chat, &story.title, opts, sc, sheet, &iyakki_scene::DrawCfg { story_text: &text, ..Default::default() })?;
        Ok(StoredPic {
            scene_text: sc.text.clone(),
            unit: sc.place_before,
            title: sc.title.clone(),
            prompt: d.prompt,
            style: opts.style.id().to_string(),
            mode: "cartoon".into(),
            ext: d.ext.to_string(),
            bytes: d.bytes,
            source: "built-in cartoon".into(),
            size: String::new(),
            variants: Vec::new(),
            look: String::new(),
            seed: None,
            provider: String::new(),
            model: String::new(),
            ms: 0,
        })
    };
    let Some((m, maker)) = model else { return cartoon().map(|p| (p, None)) };
    match draw_scene_model(chat, story, opts, sheet, sc, m, maker) {
        Ok(p) => Ok((p, None)),
        Err(why) => cartoon().map(|p| (p, Some(why))),
    }
}

/// The sentence for the person after `n` pictures were drawn: `by_model` of them by the picture model `model` (none when the machine has none), and `failed` the first reason
/// the model could not.
pub fn said_after_drawing(n: usize, by_model: usize, model: Option<&str>, failed: Option<&str>) -> String {
    let s = if n == 1 { "" } else { "s" };
    match (model, failed) {
        (Some(m), None) => format!("Drew {n} picture{s} with {m}."),
        (Some(_), Some(why)) if by_model == 0 => format!("Drew {n} picture{s} with the built-in cartoon (the picture model could not: {why})."),
        (Some(m), Some(why)) => format!("Drew {n} picture{s}: {by_model} with {m}, {} with the built-in cartoon (the picture model could not: {why}).", n - by_model),
        (None, _) => format!("Drew {n} picture{s}."),
    }
}

/// The same for one picture drawn again.
pub fn said_after_redraw(n: usize, model: Option<&str>, failed: Option<&str>) -> String {
    match (model, failed) {
        (Some(m), None) => format!("Picture {n} was drawn again with {m}."),
        (Some(_), Some(why)) => format!("Picture {n} was drawn again with the built-in cartoon (the picture model could not: {why})."),
        (None, _) => format!("Picture {n} was drawn again."),
    }
}

/// The word for the audit line: how the pictures of one run were made (never the story).
pub fn way_of(n: usize, by_model: usize) -> &'static str {
    if by_model == n {
        "image"
    } else if by_model == 0 {
        "cartoon"
    } else {
        "mixed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Said(Vec<String>);
    impl ChatBackend for Said {
        fn complete(&self, _h: &[iyakki_chat_model::Message]) -> Result<String, String> {
            Ok(self.0.first().cloned().unwrap_or_default())
        }
    }

    struct Maker {
        out: Result<Vec<u8>, String>,
        asked: Mutex<Vec<(String, String, String)>>,
    }
    impl PictureMaker for Maker {
        fn models(&self) -> Vec<(String, String)> {
            vec![("local".into(), "sd-small".into())]
        }
        fn make(&self, model: (&str, &str), prompt: &str, size: &str, _p: &ImageParams) -> Result<(Vec<u8>, u64), String> {
            self.asked.lock().unwrap().push((format!("{}/{}", model.0, model.1), prompt.to_string(), size.to_string()));
            self.out.clone().map(|b| (b, 7))
        }
    }

    fn story() -> Story {
        iyakki_story_model::parse_story("# The Moon Boat\n\nA boy found a boat made of moonlight.\n\nHe sailed away.", true)
    }

    // F-SDK-9946 (test first): the picture model draws a scene and the kept picture says so; a model that fails or sends bytes that are not a picture leaves the drawing to the
    // cartoon with the reason; with no model the cartoon draws.
    #[test]
    fn the_picture_model_draws_a_scene_and_the_cartoon_takes_over_when_it_cannot_or_there_is_none() {
        let st = story();
        let opts = StoryOptions { drawing: iyakki_story_model::DrawingMode::Cartoon, topic: "a boat".into(), ..StoryOptions::default() };
        let sheet = CharacterSheet::derive("a boat", "", &st.units().join("\n\n"));
        let sc = iyakki_story_model::scenes(&st, 8).remove(0);
        let chat = Said(vec!["A calm bay at dusk, soft light.".into()]);
        let mut pm = tiny_skia::Pixmap::new(8, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(30, 90, 200, 255));
        let good = Arc::new(Maker { out: Ok(pm.encode_png().unwrap()), asked: Mutex::default() });
        let m = ("local".to_string(), "sd-small".to_string());
        let (pic, why) = draw_one(&chat, &st, &opts, &sheet, &sc, Some((&m, &*good as &dyn PictureMaker))).unwrap();
        assert!(why.is_none());
        assert_eq!((pic.mode.as_str(), pic.ext.as_str(), pic.model.as_str(), pic.provider.as_str(), pic.size.as_str(), pic.ms), ("image", "png", "sd-small", "local", "8x4", 7));
        assert!(!pic.prompt.is_empty());
        let asked = good.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "local/sd-small");
        assert!(asked[0].1.contains("calm bay") || asked[0].1.len() > 10, "the brief is in the prompt: {}", asked[0].1);
        assert!(!asked[0].1.contains("He sailed away."), "the story's other words did not go: {}", asked[0].1);
        // the model fails
        let bad = Maker { out: Err("the model is not downloaded".into()), asked: Mutex::default() };
        let (pic, why) = draw_one(&chat, &st, &opts, &sheet, &sc, Some((&m, &bad as &dyn PictureMaker))).unwrap();
        assert_eq!(pic.mode, "cartoon");
        assert!(why.unwrap().contains("not downloaded"));
        // bytes that are not a picture
        let junk = Maker { out: Ok(b"not a picture".to_vec()), asked: Mutex::default() };
        let (pic, why) = draw_one(&chat, &st, &opts, &sheet, &sc, Some((&m, &junk as &dyn PictureMaker))).unwrap();
        assert_eq!(pic.mode, "cartoon");
        assert!(why.is_some());
        // no model at all
        let (pic, why) = draw_one(&chat, &st, &opts, &sheet, &sc, None).unwrap();
        assert_eq!((pic.mode.as_str(), why), ("cartoon", None));
    }

    #[test]
    fn the_sentences_name_the_way_each_picture_was_made() {
        assert_eq!(said_after_drawing(1, 1, Some("sd"), None), "Drew 1 picture with sd.");
        assert_eq!(said_after_drawing(2, 0, Some("sd"), Some("it is down")), "Drew 2 pictures with the built-in cartoon (the picture model could not: it is down).");
        assert_eq!(said_after_drawing(3, 1, Some("sd"), Some("x")), "Drew 3 pictures: 1 with sd, 2 with the built-in cartoon (the picture model could not: x).");
        assert_eq!(said_after_drawing(1, 0, None, None), "Drew 1 picture.");
        assert_eq!(said_after_redraw(2, Some("sd"), None), "Picture 2 was drawn again with sd.");
        assert_eq!(said_after_redraw(2, None, None), "Picture 2 was drawn again.");
        assert_eq!((way_of(2, 2), way_of(2, 0), way_of(2, 1)), ("image", "cartoon", "mixed"));
    }
}
