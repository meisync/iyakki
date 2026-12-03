//! Chat tools for the device actions of the Settings pages that had only a button (F-SDK-2331, KI-2183): the keyboard light test, the screen dim test, the
//! touch-screen probe and the built-in (T2) microphone switch. Each goes through the served `host()` call of the core, which asks for an administrator,
//! acts and writes its own audit line by names; each change asks the person on a card first. Everything goes through `cx.core`.

use serde_json::json;

use super::chat_port::ChatPort;
use super::chat_themes::{no_args, Entry, Env};

pub const TOOLS: [&str; 5] = ["keyboard_light_test", "screen_dim_test", "touch_screen_probe", "t2_microphone_status", "t2_microphone_set"];

pub const PROMPT_RULE: &str = "\nDEVICE TESTS (Settings -> Keyboard and Sound): keyboard_light_test switches the keyboard light off and on again, screen_dim_test dims the screen for a moment and puts it back, touch_screen_probe switches the USB touch screen off and on (step 1: the panel; step 2: the monitor's USB hub too, which can disconnect other devices on that hub for a moment), and t2_microphone_set allows or hides the built-in microphone of a Mac whose sound card has a switch for it. Each asks the person first and is for administrators; the core writes the audit line. t2_microphone_status only reads: absent, off or on.";

/// The ladder of the touch probe: 1 the panel, 2 the panel and its hub.
const PROBE_STEPS: std::ops::RangeInclusive<i64> = 1..=2;

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (core, e1) = (cx.core(), env.clone());
        v.push(
            Entry::change("Keyboard", "keyboard_light_test", "Test the keyboard light: it goes off and on again. For administrators; the person approves a card first.", no_args(), |_| "Test the keyboard light (off and on again)".into(), move |_| {
                let said = core.host().backlight_test(iyakki_core_api::LightKind::Keyboard)?;
                e1.audit("settings.keyboard.light_test", "chat");
                Ok(said)
            })
            .admin(),
        );
    }
    {
        let (core, e1) = (cx.core(), env.clone());
        v.push(
            Entry::change("Keyboard", "screen_dim_test", "Test the screen's brightness control: the screen dims for a moment and the old level is put back. For administrators; the person approves a card first.", no_args(), |_| "Dim the screen for a moment and put it back".into(), move |_| {
                let said = core.host().backlight_test(iyakki_core_api::LightKind::Panel)?;
                e1.audit("settings.display.dim_test", "chat");
                Ok(said)
            })
            .admin(),
        );
    }
    {
        let (core, e1) = (cx.core(), env.clone());
        let schema = json!({"type": "object", "properties": {"step": {"type": "integer", "description": "1 switches the USB touch panel off and on (the default); 2 does the same to the USB hub it hangs on, which can disconnect other devices on that hub for a moment."}}});
        v.push(
            Entry::change("Keyboard", "touch_screen_probe", "Probe the USB touch screen: switch it off and on again (step 1), or the hub it hangs on too (step 2). For administrators; the person approves a card first.", schema, |a| format!("Switch the touch screen{} off and on", if a["step"].as_i64() == Some(2) { " and its USB hub" } else { "" }), move |a| {
                let step = match a.get("step") {
                    None | Some(serde_json::Value::Null) => 1,
                    Some(s) => s.as_i64().filter(|n| PROBE_STEPS.contains(n)).ok_or("step is 1 (the panel) or 2 (the panel and its hub)")?,
                };
                let said = core.host().touch_probe(step as u8)?;
                e1.audit("settings.touch.probe", &format!("step {step} (chat)"));
                Ok(said)
            })
            .admin(),
        );
    }
    {
        let core = cx.core();
        v.push(Entry::read("Sound", "t2_microphone_status", "Say whether this Mac's built-in microphone is absent (no switch in the sound driver), hidden on purpose, or allowed. Reads only.", no_args(), move |_| {
            use iyakki_core_api::T2MicState;
            Ok(match core.host().t2_microphone() {
                T2MicState::Absent => "This system's sound driver has no switch for a built-in microphone.",
                T2MicState::Off => "The built-in microphone is hidden on purpose.",
                T2MicState::On => "The built-in microphone is allowed.",
            }
            .into())
        }));
    }
    {
        let (core, e1) = (cx.core(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean", "description": "true allows the built-in microphone, false hides it."}}, "required": ["on"]});
        v.push(
            Entry::change("Sound", "t2_microphone_set", "Allow or hide the built-in (T2) microphone of this Mac. For administrators; the person approves a card first.", schema, |a| format!("{} the built-in microphone", if a["on"].as_bool().unwrap_or(false) { "Allow" } else { "Hide" }), move |a| {
                let on = a.get("on").and_then(|x| x.as_bool()).ok_or("on is true or false")?;
                core.host().set_t2_microphone(on)?;
                e1.audit("settings.sound.t2_microphone", if on { "on (chat)" } else { "off (chat)" });
                Ok(format!("The built-in microphone is now {}.", if on { "allowed" } else { "hidden" }))
            })
            .admin(),
        );
    }
    v
}
