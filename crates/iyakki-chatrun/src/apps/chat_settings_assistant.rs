//! Chat tools for Settings -> Assistant (docs/development/CHAT-REACHABILITY.md): what the assistant remembers of the work in a workspace
//! (status, the switch, forget one workspace or one chat) and the stall limits (all models, or one provider). They do what the page does.
//! Reading is free; every change asks the person each time. Forgetting always asks, with what goes on the card, and is never granted
//! for a session. The history is the signed-in person's own.

use std::sync::Arc;
use crate::apps::chat_port::ChatPort;
use iyakki_memx::history::History;
use iyakki_shared::settings::ProviderLimits;
use iyakki_shared::settingstools::{Entry};
use iyakki_shared::settingstools::{arg_bool, arg_str, no_args};
use super::chat_settings::Env;
use serde_json::{json, Value};

const TAB: &str = "Assistant";

pub const TOOLS: [&str; 9] = ["app_tools_offer_status", "app_tools_offer_set", "assistant_memory_status", "assistant_memory_set", "assistant_memory_forget", "assistant_limits_status", "assistant_limits_set", "assistant_preset_status", "assistant_preset_set"];

pub const PROMPT_RULE: &str = "\nASSISTANT MEMORY AND LIMITS (Settings -> Assistant): app_tools_offer_status says whether the tools of the apps that are open are offered to the assistant (free); app_tools_offer_set turns that on or off for this person (asks; off keeps every open app's tools from the assistant within a moment). assistant_memory_status lists the workspaces the assistant remembers work of and the chats in them, and whether the history is on (free). assistant_memory_set turns the history on or off (asks). assistant_memory_forget forgets one workspace's history, or one chat's entries in it (always asks; it cannot be undone and is never granted for a session). assistant_limits_status shows how long a model may think or stay silent before a call is given up, for all models and per provider (free). assistant_limits_set changes them (asks; administrators). assistant_preset_status lists the assistant presets that installed bundles brought (a name, a summary) and which one this person uses (free). assistant_preset_set picks one by name, or none with an empty name (asks, with what the preset is; a preset is text only and gives no tool or permission).";

fn limit_arg(a: &Value, key: &str) -> Result<Option<u32>, String> {
    match a.get(key) {
        None => Ok(None),
        Some(v) => v.as_u64().filter(|n| *n <= 3600).map(|n| Some(n as u32)).ok_or_else(|| format!("{key} is a number of seconds from 0 (the default) to 3600")),
    }
}

fn words(v: u32) -> String {
    if v == 0 { "default".into() } else { format!("{v} s") }
}

/// The person's own switch (F-SDK-2903, F-SDK-8200): the core's app data `shell` / `app-tools-offer`; `off` keeps every open app's tools from the
/// assistant, anything else (or no key) offers them. The shell reads the same key (`iyakki_shell::shell_app_tools::OFFER_KEY`).
const OFFER_APP: &str = "shell";
const OFFER_KEY: &str = "app-tools-offer";

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let kb = cx.kb_source();
    let user = cx.user().to_string();
    let mut v = Vec::new();
    {
        let (core, user) = (cx.core(), user.clone());
        v.push(Entry::read(TAB, "app_tools_offer_status", "Say whether the tools of the apps that are open are offered to the assistant for this person. Read only.", no_args(), move |_| {
            let off = core.app_data().get(&user, OFFER_APP, OFFER_KEY).is_some_and(|v| v.trim() == "off");
            Ok(format!("The tools of open apps are {} to the assistant for you.", if off { "not offered (off)" } else { "offered (on)" }))
        }));
    }
    {
        let (core, user, e) = (cx.core(), user.clone(), env.clone());
        v.push(Entry::change(TAB, "app_tools_offer_set", "Turn the offer of the open apps' tools to the assistant on or off for this person. Off keeps every open app's tools from the assistant within a moment. The person approves a card first.", json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]}), |a| format!("Turn the offer of open apps' tools to the assistant {}", if a.get("on").and_then(Value::as_bool) == Some(false) { "off" } else { "on" }), move |a| {
            let on = arg_bool(a, "on")?;
            core.app_data().set(&user, OFFER_APP, OFFER_KEY, if on { "on" } else { "off" })?;
            e.audit("settings.assistant.app_tools", if on { "on" } else { "off" });
            Ok(format!("The tools of open apps are {} to the assistant.", if on { "offered" } else { "not offered any more" }))
        }));
    }
    {
        let (e, kb, user) = (env.clone(), kb.clone(), user.clone());
        v.push(Entry::read(TAB, "assistant_memory_status", "Show whether the assistant keeps a history of the work in each workspace, and which workspaces and chats hold entries.", no_args(), move |_| {
            let on = !e.settings.lock().map(|s| s.get().no_workspace_history).unwrap_or(false);
            let mut out = format!("History is {}.", if on { "on" } else { "off (what is already kept stays until it is forgotten)" });
            let ws = History::workspaces_of(&kb, &user);
            if ws.is_empty() {
                out.push_str("\nNo workspace has any history.");
            }
            for w in ws {
                out.push_str(&format!("\n- {}: {} entries from {} chat(s)", w.name, w.entries, w.chats));
                for (chat, n) in History::sessions_of(&kb, &user, &w.name) {
                    out.push_str(&format!("\n    chat {chat}: {n} entries"));
                }
            }
            Ok(out)
        }));
    }
    {
        let e = env.clone();
        v.push(Entry::change(TAB, "assistant_memory_set", "Turn the workspace history on or off (`remember`). Off keeps nothing new; what is kept stays. The person approves a card first.", json!({"type": "object", "properties": {"remember": {"type": "boolean"}}, "required": ["remember"]}), |a| format!("Turn the workspace history {}", if a.get("remember").and_then(Value::as_bool) == Some(true) { "on" } else { "off" }), move |a| {
            let remember = arg_bool(a, "remember")?;
            e.settings.lock().map_err(|_| "the settings are busy".to_string())?.update(|s| s.no_workspace_history = !remember).map_err(|x| x.to_string())?;
            e.audit("settings.assistant.history", if remember { "on" } else { "off" });
            Ok(format!("The workspace history is {}.", if remember { "on" } else { "off" }))
        }));
    }
    {
        let (kb2, user2, kb3, user3) = (kb.clone(), user.clone(), kb.clone(), user.clone());
        let e = env.clone();
        let find = move |kb: &Arc<dyn iyakki_memx::kb::KbSource>, user: &str, a: &Value| -> Result<(String, Option<String>, usize), String> {
            let ws = arg_str(a, "workspace")?;
            let w = History::workspaces_of(kb, user).into_iter().find(|w| w.name == ws).ok_or_else(|| format!("there is no history for the workspace `{ws}`; assistant_memory_status lists them"))?;
            match a.get("chat").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty()) {
                None => Ok((w.name, None, w.entries)),
                Some(c) => {
                    let n = History::sessions_of(kb, user, &w.name).into_iter().find(|(s, _)| s == c).map(|x| x.1).ok_or_else(|| format!("chat `{c}` left nothing in `{}`", w.name))?;
                    Ok((w.name, Some(c.to_string()), n))
                }
            }
        };
        let find2 = find.clone();
        let find3 = find.clone();
        v.push(
            Entry::change(TAB, "assistant_memory_forget", "Forget the history of one workspace (`workspace`), or only what one chat left in it (`chat`). Cannot be undone. The person approves a card first, every time.", json!({"type": "object", "properties": {"workspace": {"type": "string"}, "chat": {"type": "string", "description": "A chat id from assistant_memory_status"}}, "required": ["workspace"]}), |a| format!("Forget the history of {}{}", a.get("workspace").and_then(Value::as_str).unwrap_or("?"), a.get("chat").and_then(Value::as_str).map(|c| format!(" (chat {c} only)")).unwrap_or_default()), move |a| {
                let (ws, chat, _) = find(&kb2, &user2, a)?;
                let n = match &chat {
                    Some(c) => History::forget_session_of(&kb2, &user2, &ws, c),
                    None => History::forget_workspace_of(&kb2, &user2, &ws),
                };
                e.audit("settings.assistant.forget", &format!("{ws}{}: {n} entries", chat.map(|c| format!(" chat {c}")).unwrap_or_default()));
                Ok(format!("Forgot {n} entries."))
            })
            .with_preview(move |a| match find2(&kb3, &user3, a) {
                Ok((ws, None, n)) => format!("Forget all {n} entries of the workspace {ws}. This cannot be undone."),
                Ok((ws, Some(c), n)) => format!("Forget the {n} entries chat {c} left in {ws}. This cannot be undone."),
                Err(m) => format!("This would be refused: {m}"),
            })
            .with_refusal({
                let (kb, user) = (kb.clone(), user.clone());
                move |a| find3(&kb, &user, a).err()
            }),
        );
    }
    {
        let e = env.clone();
        let providers = cx.settings().clone();
        v.push(Entry::read(TAB, "assistant_limits_status", "Show how many seconds a model may think without answering, and stay silent, before a call is given up: for all models and for each provider that has its own (0 is the default: 60 and 120).", no_args(), move |_| {
            let st = e.settings.lock().map_err(|_| "the settings are busy".to_string())?;
            let g = st.get();
            let mut out = format!("All models: think {}, silent {}.", words(g.think_limit_secs), words(g.silence_limit_secs));
            for p in &g.providers {
                let l = g.provider_limits.get(&p.id).copied().unwrap_or_default();
                out.push_str(&format!("\n- {}: think {}, silent {}{}", p.id, words(l.think_secs), words(l.silence_secs), if l == ProviderLimits::default() { " (follows all models)" } else { "" }));
            }
            drop(st);
            let _ = &providers;
            Ok(out)
        }));
    }
    {
        let (e, e2) = (env.clone(), env.clone());
        let check = move |e: &Env, a: &Value| -> Result<(Option<String>, Option<u32>, Option<u32>), String> {
            let (t, q) = (limit_arg(a, "think_secs")?, limit_arg(a, "silence_secs")?);
            if t.is_none() && q.is_none() {
                return Err("give think_secs, silence_secs or both".into());
            }
            let p = a.get("provider").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty() && *p != "all").map(str::to_string);
            if let Some(p) = &p {
                if !e.settings.lock().map_err(|_| "the settings are busy".to_string())?.get().providers.iter().any(|x| &x.id == p) {
                    return Err(format!("there is no provider `{p}`; use `all` or an id from assistant_limits_status"));
                }
            }
            Ok((p, t, q))
        };
        let check2 = check.clone();
        v.push(
            Entry::change(TAB, "assistant_limits_set", "Change the stall limits in seconds (0 = the default): `think_secs` (pure thinking) and/or `silence_secs` (no token at all), for `all` models (default) or one `provider`. The person approves a card first. Administrators only.", json!({"type": "object", "properties": {"provider": {"type": "string"}, "think_secs": {"type": "integer"}, "silence_secs": {"type": "integer"}}}), |a| format!("Change the stall limits for {}", a.get("provider").and_then(Value::as_str).unwrap_or("all models")), move |a| {
                let (p, t, q) = check(&e, a)?;
                e.settings
                    .lock()
                    .map_err(|_| "the settings are busy".to_string())?
                    .update(|s| match &p {
                        None => {
                            s.think_limit_secs = t.unwrap_or(s.think_limit_secs);
                            s.silence_limit_secs = q.unwrap_or(s.silence_limit_secs);
                        }
                        Some(p) => {
                            let mut l = s.provider_limits.get(p).copied().unwrap_or_default();
                            l.think_secs = t.unwrap_or(l.think_secs);
                            l.silence_secs = q.unwrap_or(l.silence_secs);
                            if l == ProviderLimits::default() {
                                s.provider_limits.remove(p);
                            } else {
                                s.provider_limits.insert(p.clone(), l);
                            }
                        }
                    })
                    .map_err(|x| x.to_string())?;
                e.audit("settings.assistant.limits", &format!("{}: think {:?} silence {:?}", p.as_deref().unwrap_or("all models"), t, q));
                Ok("Saved.".into())
            })
            .admin()
            .with_refusal(move |a| check2(&e2, a).err()),
        );
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), user.clone());
        v.push(Entry::read(TAB, "assistant_preset_status", "List the assistant presets that installed bundles brought (name and summary) and say which one this person uses. A preset is text that tells the assistant what to focus on; it holds no tool or permission.", no_args(), move |_| {
            let presets = iyakki_shared::bundle_members::bundled_agent_presets(&data, &user);
            if presets.is_empty() {
                return Ok("No installed bundle brought an assistant preset: the assistant answers as it is.".into());
            }
            let chosen = iyakki_shared::bundle_members::chosen_agent_preset(&data, &user).map(|p| p.name);
            let mut out = match &chosen {
                Some(n) => format!("In use: {n}."),
                None => "No preset is in use.".to_string(),
            };
            for p in presets {
                out.push_str(&format!("\n- {}{}", p.name, if p.summary.is_empty() { String::new() } else { format!(": {}", p.summary) }));
            }
            Ok(out)
        }));
    }
    {
        let (data, user, data2, user2, e) = (cx.data_dir().to_path_buf(), user.clone(), cx.data_dir().to_path_buf(), user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"name": {"type": "string", "description": "the preset's name from assistant_preset_status; empty means no preset"}}, "required": ["name"]});
        v.push(
            Entry::change(TAB, "assistant_preset_set", "Choose the assistant preset (a way of working that an installed bundle brought) by `name`, or none with an empty name. It only adds instructions for style and focus; it gives the assistant no tool and no permission. The person approves a card first, with what the preset says it is.", schema, |a| format!("Use the assistant preset \"{}\"", a.get("name").and_then(Value::as_str).unwrap_or("")), move |a| {
                let name = a.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
                iyakki_shared::bundle_members::choose_agent_preset(&data, &user, Some(name.as_str()).filter(|n| !n.is_empty()))?;
                e.audit("settings.assistant.preset", if name.is_empty() { "none" } else { &name });
                Ok(if name.is_empty() { "The assistant answers as it is, with no preset.".to_string() } else { format!("The assistant now follows the preset {name} in this person's chats.") })
            })
            .with_preview(move |a| {
                let name = a.get("name").and_then(Value::as_str).unwrap_or("").trim();
                match iyakki_shared::bundle_members::bundled_agent_presets(&data2, &user2).into_iter().find(|p| p.name == name) {
                    Some(p) => format!("Use the assistant preset {} from an installed bundle: {}\nIt adds instructions only; it gives no tool or permission.", p.name, if p.summary.is_empty() { "no summary" } else { &p.summary }),
                    None if name.is_empty() => "Use the assistant as it is, with no preset.".to_string(),
                    None => format!("This would be refused: there is no assistant preset called {name}."),
                }
            }),
        );
    }
    v
}
