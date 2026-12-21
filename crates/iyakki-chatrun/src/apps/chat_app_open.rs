//! `app_open`: the assistant opens one of the person's apps on their screen ("open Tales for me", "launch the calendar", "start the browser"). Before this the chat
//! could not put an app in front, and a model asked to open one searched for a tool and invented a success. The tool is the core's own: it never touches the
//! Linux side. It asks the screen program (the shell of the signed-in person) through the app-tool broker, exactly as `tales_story_add` does for Tales; the shell
//! opens only an app the person's role allows and only on an unlocked screen. The person approves a card first; an unknown app is refused before the card with the
//! list of valid ids; one audit line names the app.

use std::sync::Arc;

use super::chat_settings::Env;
use iyakki_shared::settingstools::Entry;
use serde_json::{json, Value};

pub const TOOLS: [&str; 1] = ["app_open"];

/// What `app_open` declares about itself (F-ASSIST-58, KI-30300): "open the Tales app" has this tool, so it is always loaded and carries the words a person uses.
pub fn declaration() -> iyakki_toolreg::AppDecl {
    use iyakki_toolreg::{Approval, AppDecl, ToolDecl};
    AppDecl::new("apps").tool(
        ToolDecl::new("app_open", "Use when the person asks to open, launch or start an app on the screen")
            .words(&["open an app", "launch an app", "start an application", "open the Tales app", "launch calendar", "show the app on screen"])
            .approval(Approval::Asks)
            .always()
            .core(),
    )
}

pub const PROMPT_RULE: &str = "\nOPEN AN APP: when the person asks you to open, launch or start an app (\"open Tales\", \"start the calendar\"), call app_open with the app's id or title; it asks first. Never say you opened an app unless app_open answered that it is in front.";

/// What the tool needs: the apps this person may open (id and title) and the way to ask the screen to open one.
#[derive(Clone)]
pub struct Desk {
    pub apps: Vec<(String, String)>,
    pub open: Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>,
}

/// The id of the app a person's words name (id or title, any case), or the refusal with the valid ids.
fn resolve(desk: &Desk, a: &Value) -> Result<(String, String), String> {
    let want = a.get("app").and_then(Value::as_str).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).ok_or("say which `app` to open (an app id or its title)")?;
    desk.apps.iter().find(|(id, title)| *id == want || title.to_lowercase() == want).cloned().ok_or_else(|| format!("there is no app `{want}` you can open; the apps are: {}", desk.apps.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(", ")))
}

pub fn entries_with(env: &Env, desk: Desk) -> Vec<Entry> {
    let schema = json!({"type": "object", "required": ["app"], "properties": {"app": {"type": "string", "description": "The app's id (tales, calendar, browser, ...) or its title."}}});
    let (e, d1, d2, d3) = (env.clone(), desk.clone(), desk.clone(), desk);
    vec![Entry::change(
        "Apps",
        "app_open",
        "Open, launch or start an app on the person's screen (Tales, Calendar, Browser and the rest of their apps) and bring it to the front. Use it when the person says \"open the Tales app\" or \"launch calendar\". The person approves a card first.",
        schema,
        move |a| match resolve(&d3, a) {
            Ok((_, title)) => format!("Open {title}?"),
            Err(_) => "Open an app?".to_string(),
        },
        move |a| {
            let (id, _) = resolve(&d1, a)?;
            let said = (d1.open)(&id)?;
            e.audit("app.open", &id);
            Ok(said)
        },
    )
    .with_refusal(move |a| resolve(&d2, a).err()).session_grantable()]
}

/// The real tool: the apps this person's role may open, and the screen program asked through the app-tool broker.
pub fn entries(cx: &super::RunCx, env: &Env) -> Vec<Entry> {
    let user = cx.session.user.clone();
    let policy = cx.session.policy.clone();
    let apps = desk_apps(&|a| policy.allows_app(a));
    let desk = Desk {
        apps,
        open: Arc::new(move |id| match super::app_tools::host() {
            Some(h) => h.call(&user, "shell", "shell__app_open", &json!({"app": id})),
            None => Err("no screen program is connected".into()),
        }),
    };
    entries_with(env, desk)
}

/// The apps a person may open, as (id, title): every app their role allows, and `board` for whoever may open the AI IDE (KI-36201: BOARD is a tab of the IDE, not an app
/// of the policy; the shell opens the IDE for it).
pub fn desk_apps(allows: &dyn Fn(iyakki_sec::policy::App) -> bool) -> Vec<(String, String)> {
    let mut apps: Vec<(String, String)> = iyakki_sec::policy::App::ALL.into_iter().filter(|a| allows(*a)).map(|a| (a.id().to_string(), nice(&a.label()))).collect();
    if allows(iyakki_sec::policy::App::Ide) {
        apps.push(("board".to_string(), "Board".to_string()));
    }
    apps
}

/// "TALES" as "Tales" (the policy labels are upper case).
pub fn nice(label: &str) -> String {
    let l = label.to_lowercase();
    let mut c = l.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
