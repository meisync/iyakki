//! What the Tales app tells the assistant about itself: its tool specs, its declaration (F-ASSIST-58) and its skill, kept in the SDK beside the Tales port so the assistant's run
//! engine (`iyakki-chatrun`, below the apps) can declare Tales without depending on the app crate (ratchet `the_run_engine_lives_below_the_apps_and_the_image_tree_holds_no_apps`),
//! and the app (which may depend on the SDK only) re-exports them. Nothing here draws or does I/O.

use crate::assistant::ToolSpec;

/// What the app declares about its assistant tools and its skill (F-ASSIST-58, `iyakki_ui_sdk::declare`): every tool of [`tool_specs`] with the one-line purpose and
/// the words a person uses for the ones that answer a plain wish, and the skill that teaches the assistant to use them (`skills/tales-stories.md`). The chat tool
/// `tales_story_add` is the core's and is declared with the core's chat tools (`iyakki-chatrun`), under the same app.
pub fn declaration() -> crate::declare::AppDecl {
    use crate::declare::{tools_from_specs, AppDecl, SkillDecl, ToolDecl};
    let extra = vec![
        ToolDecl::new("tales_save", "Use when the person asks to keep or save the story that is on the Tales page").words(&["save the story on the page", "keep the story in Tales", "save to the Tales library"]),
        ToolDecl::new("tales_story_text", "Use when the person asks for the words of the story on the Tales page").words(&["story text", "read me the story", "what does the story say"]),
        ToolDecl::new("tales_write", "Use when the person asks Tales to write a new story from an idea").words(&["write a story", "tell a story", "bedtime story"]),
        ToolDecl::new("tales_library_list", "Use when the person asks which stories are saved in Tales").words(&["my stories", "story library", "list stories"]),
        ToolDecl::new("tales_revise", "Use when the person asks to change, rewrite or fix a saved story").words(&["revise story", "rewrite story", "change the story", "edit story"]),
        ToolDecl::new("tales_pictures_make", "Use when the person asks to draw pictures for a saved story").words(&["pictures for the story", "illustrate story", "draw the story"]),
        ToolDecl::new("tales_read", "Use when the person asks to read the story on the page aloud").words(&["read aloud", "read the story out"]),
        ToolDecl::new("tales_pdf", "Use when the person asks for a PDF of the story on the page").words(&["story pdf", "make a pdf of the story"]),
    ];
    AppDecl::new("tales").tool_list(tools_from_specs(&tool_specs(), &extra)).skill(
        SkillDecl::new("stories", "Stories and the Tales app", include_str!("../skills/tales-stories.md"))
            .triggers(&["story", "stories", "tales", "tale", "bedtime story", "fairy tale"])
            .tools(&["tales_save", "tales_story_text", "tales_revise", "tales_pictures_make", "tales_library_list", "tales_write", "tales_read", "tales_pdf", "tales_delete", "tales_read_control", "tales_versions", "tales_picture_redraw"]),
    )
}

/// The tools the app offers to the person's assistant: three free reads (the library, the story on the page, a story's text) and an asking tool for every change a
/// control makes: write, stop writing, open, save, favourite, delete, PDF, read aloud and its pause, resume and stop.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let id = "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}";
    let mut v = vec![
        ToolSpec::new("tales_library_list", "List the person's saved stories (id, title, genre, words, favourite), newest first", none, false),
        ToolSpec::new("tales_story_status", "Say what the story page shows: the title, whether the model is still writing, whether it is saved, whether it is being read aloud", none, false),
        ToolSpec::new("tales_story_text", "Give the text of the story on the page (the title and every paragraph)", none, false),
        ToolSpec::new(
            "tales_write",
            "Ask the writing model for a story from an idea (audience: kids, teens, adults; genre, length and tone by their names on the Write tab; language by name)",
            "{\"type\":\"object\",\"properties\":{\"idea\":{\"type\":\"string\"},\"audience\":{\"type\":\"string\"},\"genre\":{\"type\":\"string\"},\"length\":{\"type\":\"string\"},\"tone\":{\"type\":\"string\"},\"language\":{\"type\":\"string\"}},\"required\":[\"idea\"]}",
            true,
        ),
        ToolSpec::new("tales_write_stop", "Stop the model writing; what came so far stays", none, true),
        ToolSpec::new("tales_open", "Open a saved story on the story page (id from tales_library_list)", id, true),
        ToolSpec::new("tales_save", "Save the story on the Tales page into the library (keep it); to save a finished story from the chat use tales_story_add", none, true),
        ToolSpec::new("tales_favourite", "Turn the star of the saved story on the page on or off", none, true),
        ToolSpec::new("tales_pdf", "Make a PDF of the saved story on the page, kept beside the story (the answer names the full path, which pdf_info and pdf_text accept)", none, true),
        ToolSpec::new("tales_delete", "Delete a saved story with its text for good (id from tales_library_list)", id, true),
        ToolSpec::new("tales_read", "Read the story on the page aloud; a voice on another machine asks the person first", none, true),
        ToolSpec::new("tales_read_control", "Pause, resume or stop the reading aloud, or go to the previous or next sentence, or replay from the first", "{\"type\":\"object\",\"properties\":{\"action\":{\"type\":\"string\",\"description\":\"pause, resume, stop, previous, next or replay\"}},\"required\":[\"action\"]}", true),
    ];
    v.extend(tools_more());
    v.extend(tools_player());
    v
}

fn obj(props: &str, required: &str) -> String {
    format!("{{\"type\":\"object\",\"properties\":{props},\"required\":[{required}]}}")
}

/// The tools of the later additions. Reads are free; a choice that changes what is written, kept, drawn or played asks.
fn tools_more() -> Vec<ToolSpec> {
    let id = "{\"id\":{\"type\":\"string\"}}";
    vec![
        ToolSpec::new("tales_hints", "Say what the idea suggests (a length, a language, a kind of story, a tone) that the Write tab would use", &obj("{\"idea\":{\"type\":\"string\"}}", "\"idea\""), false),
        ToolSpec::new("tales_models", "List the writing models the person may choose from and the one in use", &obj("{}", ""), false),
        ToolSpec::new("tales_model_set", "Choose the writing model (id from tales_models); an external coding agent runs outside the system", &obj(id, "\"id\""), true),
        ToolSpec::new("tales_prefs", "Say the two preferences: keep a story when it is written, read it aloud when it is written", &obj("{}", ""), false),
        ToolSpec::new("tales_prefs_set", "Set the preferences: autosave and read_when_written (true or false)", &obj("{\"autosave\":{\"type\":\"boolean\"},\"read_when_written\":{\"type\":\"boolean\"}}", ""), true),
        ToolSpec::new("tales_revise", "Ask the writing model to change a saved story (id) as requested; the old text is kept as a version", &obj("{\"id\":{\"type\":\"string\"},\"request\":{\"type\":\"string\"}}", "\"id\",\"request\""), true),
        ToolSpec::new("tales_versions", "List the earlier texts of a saved story (id), oldest first", &obj(id, "\"id\""), false),
        ToolSpec::new("tales_version_restore", "Go back to an earlier text of a saved story (id, n from tales_versions); the text now becomes a version too", &obj("{\"id\":{\"type\":\"string\"},\"n\":{\"type\":\"integer\"}}", "\"id\",\"n\""), true),
        ToolSpec::new("tales_pictures", "List the pictures of a saved story (id)", &obj(id, "\"id\""), false),
        ToolSpec::new("tales_pictures_make", "Draw the pictures of a saved story (id)", &obj(id, "\"id\""), true),
        ToolSpec::new("tales_picture_redraw", "Draw one picture of a saved story again (id, n)", &obj("{\"id\":{\"type\":\"string\"},\"n\":{\"type\":\"integer\"}}", "\"id\",\"n\""), true),
        ToolSpec::new("tales_audio_play", "Play the sound saved with a story (id)", &obj(id, "\"id\""), true),
    ]
}

fn tools_player() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("tales_read_voices", "List the reading voices (id, label, where it runs, speed) and the one in use", "{\"type\":\"object\",\"properties\":{},\"required\":[]}", false),
        ToolSpec::new("tales_read_voice_set", "Choose the reading voice (id from tales_read_voices) and/or its speed (0.7 to 1.5); a reading that is going on goes on from its sentence with the new voice", "{\"type\":\"object\",\"properties\":{\"voice\":{\"type\":\"string\"},\"speed\":{\"type\":\"number\"}},\"required\":[]}", true),
    ]
}
