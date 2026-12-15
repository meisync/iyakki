//! The character sheet: the words it says, the model's JSON read over the words of the story, and the fall-backs.

use super::*;
use iyakki_chat_model::{ChatBackend, Message};
use iyakki_story_model::StoryOptions;
use std::sync::Mutex;

/// A chat that answers from a script, one reply per call, and counts the calls.
struct Scripted {
    replies: Mutex<Vec<Result<String, String>>>,
    calls: Mutex<usize>,
}

impl Scripted {
    fn new(replies: Vec<Result<String, String>>) -> Scripted {
        Scripted { replies: Mutex::new(replies.into_iter().rev().collect()), calls: Mutex::new(0) }
    }
    fn calls(&self) -> usize {
        *self.calls.lock().unwrap()
    }
}

impl ChatBackend for Scripted {
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        *self.calls.lock().unwrap() += 1;
        self.replies.lock().unwrap().pop().unwrap_or_else(|| Err("script exhausted".into()))
    }
}

/// A sheet with the given fields and every other field at its default.
fn with(f: impl FnOnce(&mut CharacterSheet)) -> CharacterSheet {
    let mut s = CharacterSheet::default();
    f(&mut s);
    s
}

#[test]
fn the_default_sheet_describes_a_boy_of_about_eight_in_plain_words() {
    assert_eq!(
        CharacterSheet::default().describe(),
        "a boy of about 8 with tan skin, short black hair, a yellow shirt and blue shorts, brown shoes"
    );
}

#[test]
fn a_bald_girl_with_a_skirt_hat_and_companion_is_described_in_full() {
    let s = CharacterSheet {
        name: "Arun".into(),
        gender: "girl".into(),
        age: "teen".into(),
        skin: "brown".into(),
        hair_style: "bald".into(),
        top: "red".into(),
        bottom: "green".into(),
        bottom_style: "skirt".into(),
        shoes: "white".into(),
        hat: "blue".into(),
        companion: "dog".into(),
        companion_color: "brown".into(),
        ..CharacterSheet::default()
    };
    assert_eq!(
        s.describe(),
        "Arun, a girl of about 15 with brown skin, no hair, a red top and a green skirt, white shoes, a blue hat, and a companion (brown) dog"
    );
}

#[test]
fn a_story_about_an_animal_has_no_human_character_to_describe() {
    let s = with(|s| s.human = false);
    assert_eq!(s.describe(), "an animal (no human character)");
}

#[test]
fn the_sheet_survives_a_json_round_trip() {
    let s = with(|s| {
        s.name = "Mia".into();
        s.hat = "red".into();
    });
    assert_eq!(CharacterSheet::from_json(&s.to_json()), Some(s));
}

#[test]
fn json_with_only_a_name_fills_every_other_field_from_the_defaults() {
    assert_eq!(CharacterSheet::from_json("{\"name\":\"Mia\"}"), Some(with(|s| s.name = "Mia".into())));
}

#[test]
fn a_model_reply_is_read_over_the_defaults_with_its_gender_and_bottom_style() {
    let reply = "{\"name\":\"Mia\",\"gender\":\"girl\",\"age\":\"child\",\"skin\":\"deep\",\"hair\":\"grey\",\"hair_style\":\"braids\"}";
    let want = CharacterSheet {
        name: "Mia".into(),
        gender: "girl".into(),
        skin: "deep".into(),
        hair: "grey".into(),
        hair_style: "braids".into(),
        bottom_style: "skirt".into(),
        ..CharacterSheet::default()
    };
    assert_eq!(CharacterSheet::from_reply(reply, &CharacterSheet::default()), Some(want));
}

#[test]
fn the_last_json_object_after_thinking_is_the_one_read() {
    let reply = "<think>{\"name\":\"Old\"}</think>{\"name\":\"Lia\"}";
    assert_eq!(CharacterSheet::from_reply(reply, &CharacterSheet::default()).unwrap().name, "Lia");
}

#[test]
fn a_reply_with_no_usable_field_gives_no_sheet() {
    assert_eq!(CharacterSheet::from_reply("I cannot help with that.", &CharacterSheet::default()), None);
    assert_eq!(CharacterSheet::from_reply("{\"color\":\"x\"}", &CharacterSheet::default()), None);
}

#[test]
fn a_name_with_markup_in_it_is_not_taken() {
    assert_eq!(CharacterSheet::from_reply("{\"name\":\"<b>x</b>\"}", &CharacterSheet::default()), None);
}

#[test]
fn ages_given_as_numbers_or_words_fall_into_child_teen_or_adult() {
    let base = CharacterSheet::default();
    assert_eq!(CharacterSheet::from_reply("{\"age\":\"15\"}", &base).unwrap().age, "teen");
    assert_eq!(CharacterSheet::from_reply("{\"age\":\"30\"}", &base).unwrap().age, "adult");
    assert_eq!(CharacterSheet::from_reply("{\"age\":\"11\"}", &base).unwrap().age, "child");
    assert_eq!(CharacterSheet::from_reply("{\"age\":\"teenager\"}", &base).unwrap().age, "teen");
}

#[test]
fn skin_words_map_to_the_six_skin_bands() {
    let base = CharacterSheet::default();
    let skin = |v: &str| CharacterSheet::from_reply(&format!("{{\"skin\":\"{v}\"}}"), &base).unwrap().skin;
    assert_eq!(skin("Dark brown"), "deep");
    assert_eq!(skin("olive"), "tan");
    assert_eq!(skin("medium"), "brown");
    assert_eq!(skin("black"), "dark");
    assert_eq!(skin("fair"), "pale");
}

#[test]
fn hair_words_map_grey_and_dark_and_bald_correctly() {
    let base = with(|s| s.hair = "red".into());
    let hair = |v: &str| CharacterSheet::from_reply(&format!("{{\"hair\":\"{v}\"}}"), &base).unwrap().hair;
    assert_eq!(hair("gray"), "grey");
    assert_eq!(hair("dark"), "black");
    // bald keeps the colour and sets the style, next to another usable field
    let bald = CharacterSheet::from_reply("{\"hair\":\"bald\",\"name\":\"Ed\"}", &base).unwrap();
    assert_eq!((bald.hair.as_str(), bald.hair_style.as_str(), bald.name.as_str()), ("red", "bald", "Ed"));
}

#[test]
fn a_tiger_companion_becomes_a_cat_in_orange() {
    let s = CharacterSheet::from_reply("{\"companion\":\"tiger\"}", &CharacterSheet::default()).unwrap();
    assert_eq!((s.companion.as_str(), s.companion_color.as_str()), ("cat", "#e8902c"));
}

#[test]
fn the_first_capitalised_name_in_the_notes_is_the_name() {
    assert_eq!(CharacterSheet::derive("", "Mia and Tom", "").name, "Mia");
}

#[test]
fn a_name_repeated_in_the_story_is_taken_when_the_notes_have_none() {
    assert_eq!(CharacterSheet::derive("", "", "Leo ran. Leo jumped. Sam smiled.").name, "Leo");
}

#[test]
fn a_name_said_only_once_in_the_story_is_not_taken() {
    assert_eq!(CharacterSheet::derive("", "", "Leo ran. Sam smiled.").name, "");
}

#[test]
fn girl_words_in_the_story_make_a_girl_in_a_skirt() {
    let s = CharacterSheet::derive("", "", "She saw her friend. Her mother smiled.");
    assert_eq!((s.gender.as_str(), s.bottom_style.as_str()), ("girl", "skirt"));
}

#[test]
fn an_animal_named_in_the_notes_makes_a_story_without_a_human() {
    let s = CharacterSheet::derive("", "a dog", "the dog ran");
    assert_eq!((s.human, s.companion.as_str(), s.name.as_str()), (false, "dog", ""));
}

#[test]
fn colour_words_in_the_story_set_the_clothes() {
    let s = CharacterSheet::derive("", "", "He wore a red shirt and blue shorts.");
    assert_eq!((s.top.as_str(), s.bottom.as_str()), ("red", "blue"));
}

#[test]
fn the_model_gets_the_topic_the_characters_the_story_and_the_guess() {
    let o = StoryOptions { topic: "Fox".into(), characters: "Mia".into(), ..StoryOptions::default() };
    let msgs = sheet_messages(&o, "Once upon a time.", &CharacterSheet::default());
    assert_eq!(msgs.len(), 2);
    assert!(msgs[1].content.starts_with("Idea: Fox\nCharacters: Mia\nStory:\nOnce upon a time.\n\n"));
    assert!(msgs[1].content.contains("\"gender\": \"boy\""));
}

#[test]
fn the_model_sheet_is_read_over_the_words_of_the_story() {
    let chat = Scripted::new(vec![Ok("{\"name\":\"Ada\",\"gender\":\"girl\"}".into())]);
    let o = StoryOptions { topic: "A walk".into(), ..StoryOptions::default() };
    let s = character_sheet(&chat, &o, "The day was warm.");
    assert_eq!((s.name.as_str(), s.gender.as_str(), chat.calls()), ("Ada", "girl", 1));
}

#[test]
fn a_model_that_is_down_gives_the_sheet_from_the_words() {
    let chat = Scripted::new(vec![Err("offline".into())]);
    let o = StoryOptions { topic: "A walk".into(), characters: "Mia".into(), ..StoryOptions::default() };
    let s = character_sheet(&chat, &o, "Leo ran.");
    assert_eq!(s, CharacterSheet::derive("A walk", "Mia", "Leo ran."));
    assert_eq!(chat.calls(), 1);
}

#[test]
fn a_reply_with_no_json_is_asked_again_once() {
    let chat = Scripted::new(vec![Ok("sorry, no".into()), Ok("{\"name\":\"Ada\"}".into())]);
    let s = character_sheet(&chat, &StoryOptions::default(), "Once.");
    assert_eq!((s.name.as_str(), chat.calls()), ("Ada", 2));
}

#[test]
fn skin_and_hair_names_give_their_exact_colours() {
    assert_eq!(skin_rgb("deep"), [0x84, 0x52, 0x36]);
    assert_eq!(skin_rgb("not a skin"), [0xdc, 0xa5, 0x78]);
    assert_eq!(hair_rgb("grey"), [0x9a, 0x9a, 0xa2]);
    assert_eq!(hair_rgb("pink"), [0xf0, 0x8c, 0xb4]);
}

#[test]
fn a_reply_that_says_woman_gives_a_woman_and_not_a_man() {
    let s = CharacterSheet::from_reply(r#"{"gender":"woman"}"#, &CharacterSheet::default()).unwrap();
    assert_eq!(s.gender, "woman");
    let s = CharacterSheet::from_reply(r#"{"gender":"man"}"#, &CharacterSheet::default()).unwrap();
    assert_eq!(s.gender, "man");
    let s = CharacterSheet::from_reply(r#"{"gender":"girl"}"#, &CharacterSheet::default()).unwrap();
    assert_eq!(s.gender, "girl");
}
