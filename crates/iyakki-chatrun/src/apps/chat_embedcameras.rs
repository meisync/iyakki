//! Chat tools for the embedded camera views (F-SDK-165): `embedded_cameras_status` (free) says whether apps may show this person's cameras
//! in their own windows and how many views are open now; `embedded_cameras_set` (asks every time) switches it. Both go through the core
//! (`cx.core.cameras()`): the same call a Settings page would make, never the agent's data folder. Switching off closes the person's open
//! views at once, so nothing more is pulled from a camera. Which camera a person may watch is not a switch of this: it is the camera's own
//! list of people (the Cameras app, `cameras_access`).

use super::chat_settings::{arg_bool, arg_str, no_args, Entry, Env};
use serde_json::json;

use super::chat_port::ChatPort;

pub const TOOLS: [&str; 7] = ["embedded_cameras_status", "embedded_cameras_set", "embedded_cameras_grants", "embedded_cameras_grant_remove", "camera_consent_status", "camera_consent_set", "camera_consent_revoke"];

pub const PROMPT_RULE: &str = "\nEMBEDDED CAMERA VIEWS: embedded_cameras_status says whether apps may show this person's cameras inside their own windows (a camera view, like a live picture panel) and how many views are open now (free). embedded_cameras_set switches that on or off (asks first); off closes every open view at once and no picture is pulled. Which cameras a person may watch is decided by each camera's own list of people (cameras_access), and every view asks the person on a card before it shows anything; a snapshot asks again every time. The card of a view offers four yes answers (always, while the app is open, this session, just this once); embedded_cameras_grants lists the kept ones (free) and embedded_cameras_grant_remove takes one app's back (asks first). camera_consent_status (free) says the same with the four answers named; camera_consent_set (asks first) keeps a yes for an app without opening a view (scope always, session or while_open; the person's own press on the card is what makes it) and camera_consent_revoke (asks first) takes an app's back. Never call camera_consent_set unless the person asked for that exact app and scope.";

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "embedded_cameras_status", "Say whether apps may show this person's cameras in their own windows, and how many embedded camera views are open now. Read only.", no_args(), move |_| {
            let c = core.cameras();
            Ok(format!("Camera views in apps are {} for you. {} open now.", if c.enabled(&user) { "on" } else { "off (or this system has none)" }, match c.open_views(&user) {
                0 => "None are".to_string(),
                1 => "One view is".to_string(),
                n => format!("{n} views are"),
            }))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]});
        v.push(Entry::change("Cameras", "embedded_cameras_set", "Switch camera views in apps on or off for this person. Off closes every open view and nothing more is pulled from a camera. The person approves a card first.", schema, |a| format!("Turn camera views in apps {}", if a["on"].as_bool().unwrap_or(true) { "on" } else { "off" }), move |a| {
            let on = arg_bool(a, "on")?;
            core.cameras().set_enabled(&user, on).map_err(|e| e.to_string())?;
            e.audit("settings.cameras", &format!("Camera views in apps: {}.", if on { "on" } else { "off" }));
            Ok(format!("Camera views in apps are {}.", if on { "on" } else { "off, and the open ones are closed" }))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "embedded_cameras_grants", "List the camera yes answers kept for apps (an app, how long: while it is open, this session or always, and the cameras). Read only.", no_args(), move |_| {
            let g = core.cameras().camera_grants(&user);
            if g.is_empty() {
                return Ok("No app has a kept yes for your cameras: each one asks on its card.".to_string());
            }
            Ok(g.iter().map(|g| format!("{}: {} ({})", g.app, g.names.join(", "), g.scope.word())).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}}, "required": ["app"]});
        v.push(Entry::change("Cameras", "embedded_cameras_grant_remove", "Take back every kept camera yes of one app (named as in embedded_cameras_grants). The app asks on its card again. There is no tool that adds or widens one: only the person's card at a view does. The person approves a card first.", schema, |a| format!("Take back the camera yes of the app {}", a["app"].as_str().unwrap_or("?")), move |a| {
            let app = arg_str(a, "app")?;
            core.cameras().remove_camera_grant(&user, &app)?;
            e.audit("settings.cameras", &format!("Camera yes of {app} taken back."));
            Ok(format!("The kept camera yes of {app} is taken back; it asks on its card again."))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "camera_consent_status", "Say which apps hold a kept camera yes (the app, the cameras, and how long: always, this session, or while the app is open) and name the four answers a camera card offers: Always, While this app is open, This session, Just this once. Read only.", no_args(), move |_| {
            let g = core.cameras().camera_grants(&user);
            let words = "The camera card of every app offers: Always (kept until you take it back in Settings, Privacy, Camera), While this app is open (the default), This session (until you sign out or the device restarts), Just this once (asks again next time).";
            if g.is_empty() {
                return Ok(format!("No app has a kept yes for your cameras: each one asks on its card. {words}"));
            }
            Ok(format!("{}\n{words}", g.iter().map(|g| format!("{}: {} ({})", g.app, g.names.join(", "), g.scope.word())).collect::<Vec<_>>().join("\n")))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}, "scope": {"type": "string", "enum": ["always", "session", "while_open"]}, "cameras": {"type": "array", "items": {"type": "string"}}}, "required": ["app", "scope"]});
        v.push(Entry::change("Cameras", "camera_consent_set", "Keep a camera yes for one app without opening a view: scope always (until taken back), session (until sign-out) or while_open (until the app closes); cameras are ids or names (none named means all of the person's cameras). The person approves a card first, on the screen. Use only when the person asked for that exact app and scope.", schema, |a| format!("Let the app {} see live pictures of {} ({})", a["app"].as_str().unwrap_or("?"), match a["cameras"].as_array().map(Vec::len) { Some(n) if n > 0 => format!("{n} named camera(s)"), _ => "all your cameras".to_string() }, a["scope"].as_str().unwrap_or("?")), move |a| {
            let app = arg_str(a, "app")?;
            let scope = match arg_str(a, "scope")?.as_str() {
                "always" => iyakki_core_api::cameras::GrantScope::Always,
                "session" => iyakki_core_api::cameras::GrantScope::Session,
                "while_open" => iyakki_core_api::cameras::GrantScope::WhileOpen,
                "once" => return Err("just this once is answered on the camera card only; nothing is kept".to_string()),
                other => return Err(format!("the scope is always, session or while_open, not {other}")),
            };
            let known = core.cameras().list(&user, &app);
            let mut ids = Vec::new();
            for w in a["cameras"].as_array().cloned().unwrap_or_default() {
                let w = w.as_str().ok_or("cameras are texts")?.to_string();
                let c = known.iter().find(|c| c.id == w || c.name.eq_ignore_ascii_case(&w)).ok_or_else(|| format!("no camera of yours is named {w}"))?;
                ids.push(c.id.clone());
            }
            core.cameras().set_camera_grant(&user, &app, scope, &ids)?;
            e.audit("settings.cameras", &format!("Camera yes of {app} kept ({}).", scope.word()));
            Ok(format!("The app {app} may now show your cameras: {}.", scope.word()))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}}, "required": ["app"]});
        v.push(Entry::change("Cameras", "camera_consent_revoke", "Take back every kept camera yes of one app (named as in camera_consent_status). The app asks on its card again. The person approves a card first.", schema, |a| format!("Take back the camera yes of the app {}", a["app"].as_str().unwrap_or("?")), move |a| {
            let app = arg_str(a, "app")?;
            core.cameras().remove_camera_grant(&user, &app)?;
            e.audit("settings.cameras", &format!("Camera yes of {app} taken back."));
            Ok(format!("The kept camera yes of {app} is taken back; it asks on its card again."))
        }));
    }
    v
}
