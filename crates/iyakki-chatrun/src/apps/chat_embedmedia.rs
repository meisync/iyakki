//! Chat tools for the embedded media player (F-SDK-148): `embedded_media_status` (free) says whether apps may play sound and video in their
//! own windows for this person and how many players are open; `embedded_media_set` (asks every time) switches it. Both go through the core
//! (`cx.core.media()`): the same call a Settings page would make, never the agent's data folder. Switching off stops every open player at once.

use super::chat_settings::{arg_bool, no_args, Entry, Env};
use serde_json::json;

use super::chat_port::ChatPort;

pub const TOOLS: [&str; 2] = ["embedded_media_status", "embedded_media_set"];

pub const PROMPT_RULE: &str = "\nEMBEDDED MEDIA PLAYER (Settings -> Sound): embedded_media_status says whether apps may play sound inside their own windows (a sound player in an app, with its own play, pause and seek) and how many players are open now (free). embedded_media_set switches that on or off (asks first); off stops every open player at once. An app plays the person's own sound files; an internet address or a radio station asks the person first. The sound goes through the same mixer as everything else, so the person's volume applies.";

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Sound", "embedded_media_status", "Say whether apps may play sound in their own windows for this person, and how many embedded players are open now. Read only.", no_args(), move |_| {
            let m = core.media();
            Ok(format!("Embedded sound players are {} for you. {} open now.", if m.enabled(&user) { "on" } else { "off (or this system has none)" }, match m.open_sessions(&user) {
                0 => "None are".to_string(),
                1 => "One player is".to_string(),
                n => format!("{n} players are"),
            }))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]});
        v.push(Entry::change("Sound", "embedded_media_set", "Switch embedded sound players in apps on or off for this person. Off stops every open player. The person approves a card first.", schema, |a| format!("Turn embedded sound players {}", if a["on"].as_bool().unwrap_or(true) { "on" } else { "off" }), move |a| {
            let on = arg_bool(a, "on")?;
            core.media().set_enabled(&user, on)?;
            e.audit("settings.sound.embedded", &format!("Embedded sound players: {}.", if on { "on" } else { "off" }));
            Ok(format!("Embedded sound players are {}.", if on { "on" } else { "off, and the open ones are stopped" }))
        }));
    }
    v
}

