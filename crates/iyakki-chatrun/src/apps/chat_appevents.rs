//! Chat tools for the events apps hear (F-SDK-188, Settings -> App events): `app_events_list` (free), `app_events_register`,
//! `app_events_unregister`, `app_events_switch` and `app_events_replay_missed` (each asks the person on a card). All of them go through the
//! core (`cx.core.app_events()`): the same call the page makes, with the same scope and file-policy checks, and the audit lines name events
//! and numbers, never a payload value. A tool never reads or shows a payload.

use super::chat_settings::{arg_bool, arg_str, no_args, Entry, Env};
use iyakki_shared::agent::Tools;
use serde_json::json;
use std::sync::Arc;

use super::chat_port::ChatPort;

pub const TOOLS: [&str; 10] = ["app_events_list", "app_events_catalogue", "app_events_register", "app_events_unregister", "app_events_switch", "app_events_replay_missed", "app_actions_pending", "app_actions_decide", "app_permissions_status", "app_permissions_set"];

pub const PROMPT_RULE: &str = "\nAPP EVENTS (Settings -> App events): app_events_list says which events each of this person's apps listens to, what each lets the app hear, how many wait for it and whether the person switched it off (free). app_events_catalogue lists the events that exist and the permission each needs (free). app_events_register, app_events_unregister, app_events_switch (true or false) and app_events_replay_missed (hands the app the events it was already given, again, marked late) each ask the person first. An app hears an event only if it registered for it, holds the permission and the person has not switched it off; an app that does not run gets what happened at its next start, marked late, and one `missed` count if the queue dropped events. Events never carry secrets or the values of settings; the tools never show a payload. APP ACTIONS: an app that heard an event may ask for a chat tool to run; nothing runs until the person answers. app_actions_pending lists the requests waiting (app, tool; free). app_actions_decide (asks; the card names the app, the tool and its arguments) runs the tool when approve is true and drops the request when false. Never approve for the person: they answer the card. app_permissions_status (free) says what each app holds now and the last change of its permissions that was told to it (who changed it, what was granted and taken away); names only. app_permissions_set (asks) takes one permission away from an app, or gives back one the person took away (allow true or false): the app is told at once and the events registrations that needed it end; it cannot give an app more than it was approved for.";

pub fn app_arg(a: &serde_json::Value) -> Result<String, String> {
    arg_str(a, "app")
}

pub fn entries(cx: &dyn ChatPort, _env: &Env, inner: Arc<dyn Tools>) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("App events", "app_events_list", "List which events each app listens to: the app, the event, what it lets the app hear, how many wait, and whether it is switched off. Read only; no payloads.", no_args(), move |_| {
            let apps = core.app_events().apps(&user);
            if apps.is_empty() {
                return Ok("No app listens to events yet.".into());
            }
            let mut out = String::new();
            for (app, regs) in apps {
                for r in regs {
                    let what = if r.filter.is_empty() { r.event } else { format!("{} ({})", r.event, r.filter) };
                    out.push_str(&format!("{app}: {what} - {} - {}\n", r.gives, if r.enabled { format!("{} waiting", r.pending) } else { "switched off".into() }));
                }
            }
            Ok(out)
        }));
    }
    {
        let core = cx.core();
        v.push(Entry::read("App events", "app_events_catalogue", "List the events an app can register for, with the permission each needs and its fields (never values). Read only.", no_args(), move |_| {
            let c = core.app_events().catalogue();
            if c.is_empty() {
                return Ok("This system has no app events.".into());
            }
            Ok(c.iter().map(|e| format!("{} v{} [{}]: {}{}", e.name, e.version, e.scope, e.gives, if e.timer { " (timer: runs only while an app listens)" } else { "" })).collect::<Vec<_>>().join("\n"))
        }));
    }
    let schema_reg = json!({"type": "object", "properties": {"app": {"type": "string"}, "event": {"type": "string"}, "filter": {"type": "string", "description": "a settings key prefix or a folder in the home, for the events that take one"}}, "required": ["app", "event"]});
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::change("App events", "app_events_register", "Let an app hear an event. It must hold the event's permission. The person approves a card first.", schema_reg.clone(), |a| format!("Let {} hear {}", a["app"].as_str().unwrap_or("an app"), a["event"].as_str().unwrap_or("an event")), move |a| {
            let (app, ev) = (app_arg(a)?, arg_str(a, "event")?);
            let filter = a.get("filter").and_then(|f| f.as_str()).unwrap_or("");
            core.app_events().register(&user, &app, &ev, filter)?;
            Ok(format!("{app} now hears {ev}."))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::change("App events", "app_events_unregister", "Stop an app hearing an event; what waited for it is dropped. The person approves a card first.", schema_reg, |a| format!("Stop {} hearing {}", a["app"].as_str().unwrap_or("an app"), a["event"].as_str().unwrap_or("an event")), move |a| {
            let (app, ev) = (app_arg(a)?, arg_str(a, "event")?);
            core.app_events().unregister(&user, &app, &ev, a.get("filter").and_then(|f| f.as_str()).unwrap_or(""))?;
            Ok(format!("{app} no longer hears {ev}."))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}, "event": {"type": "string"}, "filter": {"type": "string"}, "on": {"type": "boolean"}}, "required": ["app", "event", "on"]});
        v.push(Entry::change("App events", "app_events_switch", "Switch one event of one app off or on without removing the app's registration (the switch on Settings -> App events). The person approves a card first.", schema, |a| format!("Turn {} for {} {}", a["event"].as_str().unwrap_or("an event"), a["app"].as_str().unwrap_or("an app"), if a["on"].as_bool().unwrap_or(true) { "on" } else { "off" }), move |a| {
            let (app, ev, on) = (app_arg(a)?, arg_str(a, "event")?, arg_bool(a, "on")?);
            core.app_events().set_enabled(&user, &app, &ev, a.get("filter").and_then(|f| f.as_str()).unwrap_or(""), on)?;
            Ok(format!("{ev} for {app} is {}.", if on { "on" } else { "off, and nothing waits for it" }))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}, "after": {"type": "integer", "description": "hand over the events after this sequence number again (0 = all that are kept)"}}, "required": ["app"]});
        v.push(Entry::change("App events", "app_events_replay_missed", "Give an app the events it was already delivered again (up to the last 50), marked late, for an app that crashed before it handled them. Dropped events cannot come back. The person approves a card first.", schema, |a| format!("Give {} its recent events again", a["app"].as_str().unwrap_or("an app")), move |a| {
            let app = app_arg(a)?;
            let after = a.get("after").and_then(|n| n.as_u64()).unwrap_or(0);
            let n = core.app_events().requeue(&user, &app, after)?;
            Ok(format!("{n} events wait for {app} again; it gets them with its next poll, marked late."))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string", "description": "one app; leave out for every app that has registrations or a permission change"}}});
        v.push(Entry::read("App events", "app_permissions_status", "List what an app may do now (the names of its capabilities and scopes) and the last change of that told to it: when, who changed it, what was granted and taken away, which registrations ended, whether it must restart. Names only, no payload values. Read only.", schema, move |a| {
            let ev = core.app_events();
            let apps: Vec<String> = match a.get("app").and_then(|x| x.as_str()) {
                Some(one) => vec![one.to_string()],
                None => ev.known_apps(&user),
            };
            if apps.is_empty() {
                return Ok("No app has registrations or a permission change yet.".into());
            }
            Ok(apps.iter().map(|app| {
                let (held, last) = ev.permissions(&user, app);
                format!("{app}: holds [{}]; last change: {}", held.join(", "), last.unwrap_or_else(|| "none told yet".into()))
            }).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}, "permission": {"type": "string", "description": "the permission's name, for example events.network or files.read"}, "allow": {"type": "boolean", "description": "false takes it away, true gives back one that was taken away"}}, "required": ["app", "permission", "allow"]});
        v.push(Entry::change("App events", "app_permissions_set", "Take one permission away from an app, or give back one the person took away. The app is told at once. It cannot give an app more than it was approved for. The person approves a card first.", schema, |a| format!("{} {} {}", if a["allow"].as_bool().unwrap_or(false) { "Give back" } else { "Take away" }, a["permission"].as_str().unwrap_or("a permission"), if a["allow"].as_bool().unwrap_or(false) { format!("to {}", a["app"].as_str().unwrap_or("an app")) } else { format!("from {}", a["app"].as_str().unwrap_or("an app")) }), move |a| {
            let (app, scope, allow) = (app_arg(a)?, arg_str(a, "permission")?, arg_bool(a, "allow")?);
            core.app_events().set_permission(&user, &app, &scope, allow, "person")?;
            Ok(format!("{app} {} {scope}.", if allow { "may use" } else { "may no longer use" }))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("App events", "app_actions_pending", "List the chat tool requests apps made after hearing an event and that wait for the person: the id, the app and the tool. Read only; arguments are shown on the card of app_actions_decide.", no_args(), move |_| {
            let p = core.app_actions().pending(&user);
            if p.is_empty() {
                return Ok("No app request is waiting.".into());
            }
            Ok(p.iter().map(|x| format!("{}: {}", x.id, x.summary())).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        let (core, user, tools) = (cx.core(), cx.user().to_string(), inner);
        let (core2, user2) = (cx.core(), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"id": {"type": "string"}, "approve": {"type": "boolean"}}, "required": ["id", "approve"]});
        v.push(Entry::change("App events", "app_actions_decide", "Answer a chat tool request an app made after hearing an event: approve runs the tool with the arguments the app gave, decline drops the request. The person approves a card that names the app, the tool and its arguments.", schema, move |a| {
            let id = a["id"].as_str().unwrap_or("");
            match core2.app_actions().pending(&user2).into_iter().find(|p| p.id == id) {
                Some(p) => format!("{} {} for {}{}", if a["approve"].as_bool().unwrap_or(false) { "Run" } else { "Drop the request for" }, p.tool, p.app, if p.args.is_empty() { String::new() } else { format!(" with {}", p.args.chars().take(200).collect::<String>()) }),
                None => "Answer a request that is no longer waiting".into(),
            }
        }, move |a| {
            let (id, approve) = (arg_str(a, "id")?, arg_bool(a, "approve")?);
            let p = core.app_actions().take(&user, &id).ok_or("no such request is waiting")?;
            if !approve {
                return Ok(format!("{}'s request to run {} was dropped.", p.app, p.tool));
            }
            if !tools.defs().iter().any(|d| d.spec.name == p.tool) {
                return Err(format!("there is no tool called {}", p.tool));
            }
            let args: serde_json::Value = if p.args.is_empty() { json!({}) } else { serde_json::from_str(&p.args).map_err(|e| e.to_string())? };
            let out = tools.call(&p.tool, &args)?;
            Ok(format!("{} ran for {}: {}", p.tool, p.app, out.chars().take(600).collect::<String>()))
        }));
    }
    v
}

