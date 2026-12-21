//! The assistant adds a story to Tales from any app (KI-24300). The Tales tools of the app itself (`tales_write`, `tales_save`, `tales_open`) are offered only while
//! Tales is open, so a person who asked in Chat for "a 5 page story in Tales" got the text and no way to keep it. `tales_story_add` is the core's own tool: it
//! saves the story into the person's story store (Tales' own folder, through the same parser and store the Tales app uses; never anywhere else), then asks the screen
//! program to open Tales on it. The person approves a card first; Tales has to be allowed by the person's policy; one audit line names the story.

use std::sync::Arc;

use super::chat_settings::Env;
use iyakki_shared::settingstools::Entry;
use serde_json::{json, Value};

pub const TOOLS: [&str; 1] = ["tales_story_add"];

/// What Tales' core chat tool declares about itself (F-ASSIST-58, KI-30300): the plain wish "save to Tales" has this tool, so it is always loaded and carries the
/// words a person uses. It joins the Tales app's own declaration (`iyakki_ui_sdk::talestools::declaration`) under the app id `tales`.
pub fn declared_tools() -> Vec<iyakki_toolreg::ToolDecl> {
    use iyakki_toolreg::{Approval, ToolDecl};
    vec![ToolDecl::new("tales_story_add", "Use when the person asks to save, keep or add a finished story, or a story file, to Tales")
        .words(&["save story to Tales library", "add a story to Tales", "keep a finished story", "story file in Tales", "save to Tales"])
        .approval(Approval::Asks)
        .always()
        .core()]
}

pub const PROMPT_RULE: &str = "\nSTORIES IN TALES FROM ANY APP: when the person asks for a story \"in Tales\" (or to keep or add a story to Tales), write the story and call tales_story_add (title, text, or path of a file the story is already in, optional audience kids|teen|adult and language): it saves the story into the person's Tales library and opens Tales on it (asks first). Put each page under its own heading (## Page 1 ...) in the text. When the person asked for a story but did NOT mention Tales, write it and then offer: \"Save this in Tales?\"; call tales_story_add only if they say yes. Never save a story into Tales on your own. Do not write story files yourself and do not say you have no tool for Tales.";

/// The longest story text taken (bytes).
pub const MAX_TEXT: usize = 200_000;

/// What the tool needs from the machine: the person's story store, whether the policy lets them use Tales, the clock, and the way to ask the screen to open Tales on a story.
#[derive(Clone)]
pub struct Desk {
    pub store: Arc<dyn Fn() -> Option<iyakki_shared::story::StoryStore> + Send + Sync>,
    pub tales_allowed: bool,
    pub now: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Reads a story file the person may read (by its absolute path); see `read_story_file`.
    pub read: Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>,
    pub show: Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>,
}

/// Read a story file for the tool: an absolute path, resolved (links followed) and still inside what the person's policy lets them read, a plain file, at most `MAX_TEXT` bytes of text.
pub fn read_story_file(policy: &iyakki_sec::policy::Policy, user: &str, path: &str) -> Result<String, String> {
    if !std::path::Path::new(path).is_absolute() {
        return Err("`path` must be the whole path of the file".into());
    }
    let real = std::fs::canonicalize(path).map_err(|_| format!("there is no file at {path}"))?;
    if !policy.allows_read(user, &real.to_string_lossy()) {
        return Err(format!("you may not read {path}, so it cannot be added to Tales"));
    }
    let md = std::fs::metadata(&real).map_err(|e| e.to_string())?;
    if !md.is_file() || md.len() as usize > MAX_TEXT {
        return Err(format!("{path} is not a text file of at most {MAX_TEXT} bytes"));
    }
    String::from_utf8(std::fs::read(&real).map_err(|e| e.to_string())?).map_err(|_| format!("{path} is not text"))
}

/// Why this call cannot work, found before the person is asked.
fn check(desk: &Desk, a: &Value) -> Result<(String, String, iyakki_shared::story::StoryOptions), String> {
    if !desk.tales_allowed {
        return Err("Tales is not allowed for this account, so no story can be added to it.".into());
    }
    let from_file;
    let text = match (a.get("text").and_then(Value::as_str), a.get("path").and_then(Value::as_str)) {
        (Some(t), _) => t,
        (None, Some(p)) => {
            from_file = (desk.read)(p)?;
            from_file.as_str()
        }
        (None, None) => return Err("say `text`, the whole story, or `path`, the file it was written to".into()),
    };
    if text.trim().is_empty() {
        return Err("the story text is empty".into());
    }
    if text.len() > MAX_TEXT {
        return Err(format!("the story is longer than {MAX_TEXT} bytes"));
    }
    let title = iyakki_shared::story::one_line(a.get("title").and_then(Value::as_str).unwrap_or(""));
    let mut o = iyakki_shared::story::StoryOptions::default();
    o.audience = match a.get("audience").and_then(Value::as_str).map(|s| s.trim().to_lowercase()).as_deref() {
        None | Some("") | Some("kids") => iyakki_shared::story::Audience::Kids,
        Some("teen") => iyakki_shared::story::Audience::Teen,
        Some("adult") => iyakki_shared::story::Audience::Adult,
        Some(other) => return Err(format!("audience `{other}` is not kids, teen or adult")),
    };
    if let Some(l) = a.get("language").and_then(Value::as_str).map(iyakki_shared::story::one_line).filter(|l| !l.is_empty()) {
        o.language = l.chars().take(40).collect();
    }
    o.topic = title.chars().take(80).collect();
    Ok((title, text.to_string(), o))
}

pub fn entries_with(env: &Env, desk: Desk) -> Vec<Entry> {
    let schema = json!({"type": "object", "properties": {
        "title": {"type": "string", "description": "The story's title (default: the file's or text's first heading)."},
        "text": {"type": "string", "description": "The whole story, each page under its own heading as written. Give this or `path`."},
        "path": {"type": "string", "description": "The whole path of a text file the story is already written in (e.g. in the chat work folder); give this instead of sending the text again."},
        "audience": {"type": "string", "description": "kids, teen or adult (default kids)."},
        "language": {"type": "string", "description": "The story's language (default English)."}}});
    let (e, d1, d2) = (env.clone(), desk.clone(), desk);
    vec![Entry::change(
        "Tales",
        "tales_story_add",
        "Save a finished story into the person's Tales library (their own story folder, nothing else) and open Tales on it: use it for \"save to Tales\", \"keep this story\", \"add it to my Tales library\". Give the story as `text`, or as `path` when it is already a file (a story you wrote to a file is saved by its path, no need to send it again). Use it only when the person asked for the story in Tales or said yes to \"Save this in Tales?\". The person approves a card first.",
        schema,
        |a| format!("Add the story \"{}\" to Tales and open it", a.get("title").and_then(Value::as_str).or_else(|| a.get("path").and_then(Value::as_str)).unwrap_or("")),
        move |a| {
            let (title, text, o) = check(&d1, a)?;
            let store = (d1.store)().ok_or("the story library is not available here")?;
            let mut story = iyakki_shared::story::parse_story(&text, true);
            if !title.is_empty() {
                story.title = title;
            }
            let saved = store.save(&story, &o, (d1.now)())?;
            e.audit("tales.story.add", &saved.id);
            Ok(match (d1.show)(&saved.id) {
                Ok(()) => format!("Added '{}' to Tales and opened it.", saved.title),
                Err(why) => format!("Added '{}' to Tales; Tales could not be opened on it now ({why}), open Tales to read it.", saved.title),
            })
        },
    )
    .with_refusal(move |a| check(&d2, a).err()).session_grantable()]
}

/// The real tool: the story store and the policy of this person, the clock of the core, and the screen program asked through the app-tool broker.
pub fn entries(cx: &super::RunCx, env: &Env) -> Vec<Entry> {
    let (c1, user) = (cx.clone(), cx.session.user.clone());
    let policy = cx.session.policy.clone();
    let desk = Desk {
        read: Arc::new({
            let u = user.clone();
            move |p| read_story_file(&policy, &u, p)
        }),
        store: Arc::new(move || c1.b5().story_store(&c1.session.policy, &c1.session.user, c1.data_dir())),
        tales_allowed: cx.session.policy.allows_app(iyakki_sec::policy::App::Tales),
        now: Arc::new(|| iyakki_clock::now_unix().max(0) as u64),
        show: Arc::new(move |id| match super::app_tools::host() {
            Some(h) => h.call(&user, "shell", "shell__tales_show", &json!({"id": id})).map(|_| ()),
            None => Err("no screen program is connected".into()),
        }),
    };
    entries_with(env, desk)
}
