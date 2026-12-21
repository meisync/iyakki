//! The assistant's tools for Settings pages whose code lives in the shell: Keyboard (`keyboard_status`, `keyboard_set`), Time (`time_status`,
//! `time_set`, `clock_face_set`), Browser custom headers (`browser_headers_list`, `browser_headers_enable`, `browser_headers_delete`) and
//! Home layout groups (`home_layout_list`, `home_layout_group`). Each tool ends in the function the page calls (`apply_keyboard`, the
//! settings store, `browserheaders::Store`, `layout::Layout`), so a change by chat and a change on the page cannot differ. Reads are free,
//! every change asks. A header's value is a secret: it is typed on the page into the vault and never passes through the chat.
//! `wrap` also puts the agent crate's groups (views, notifications, screen saver, Apps access, Connect a client) in front of the other tools.

use std::sync::Arc;

use crate::apps::chat_port::{AgentHelpers, ChatPort, CxChat};

use iyakki_shared::agent::Tools;
use iyakki_core_api::Core;
use iyakki_agent_api::{HeaderRuleStore, HeaderValues as Values};
use iyakki_shared::keyboard::{FN_MODES, TOUCHBAR_CHOICES};
use iyakki_shared::keyboard::KeyboardSettings;
use iyakki_shared::layout::{Layout, BUILTIN};
pub use iyakki_shared::settingstools::{arg_bool, arg_str, no_args, Entry, SettingsTools};
pub use iyakki_shared::settingstools::TypedEnv as Env;
use serde_json::{json, Value};

use super::RunCx;

pub const PROMPT_RULE: &str = "\nDISPLAY (Settings -> Display): displays_status says how each connected display looks to the computer and whether its list of sizes matches what it can do (free). displays_look_again reads the displays again when one shows a smaller size than it can do, for example a 4K monitor plugged in by USB-C that only offers 1920x1080 (free; it also happens by itself on a plug-in). displays_size_set (administrators; asks first) chooses the resolution of a connected display from the sizes it offers: it is kept in the person's display file and used the next time the shell drives that display; with one screen the shell drives it only when Screen features is Always on, so the tool turns that on and says so. KEYBOARD (Settings -> Keyboard, administrators): keyboard_status shows the input profile, function keys, key repeat, trackpad and scrolling choices (free); keyboard_set changes the ones you name and applies them at once (asks first). TIME (Settings -> Time): time_status shows the zone, network time and server (free); time_set changes them (administrators; asks first); timezone_detect looks the zone up from the public IP address now (administrators; asks first; read the result with time_status); clock_face_set changes the person's own 12-hour clock and seconds (asks first). POINTER SPEED (Settings -> Keyboard, administrators): pointer_speed_status shows how fast the mouse and the touchpad move, in percent (free); pointer_speed_set changes the mouse speed (mouse_pct) and/or the touchpad speed (touchpad_pct), 25 to 300 with 100 the default, applied at once (asks first). BROWSER CUSTOM HEADERS: browser_headers_list shows the rules without their values (free); browser_headers_enable and browser_headers_delete ask first. BROWSER PLUG-INS (the full web engine): browser_plugins_list shows the person's own scripts, style sheets and User-Agent (free; none until one is added); browser_plugin_add (asks) adds one, always off, a script or style must name its sites; browser_plugin_enable (asks) turns one on or off; browser_plugin_remove (asks) removes one. You cannot add a header or read its value: the person types the value on the Settings page, it goes to their vault. BROWSER ADS AND TRACKERS: browser_block_status shows the switch, the downloaded filter lists (rules, age, licence, source) and the allowed sites (free); browser_block_set switches blocking, browser_block_download fetches EasyList, EasyPrivacy, uBlock filters, all three (standard means EasyList and EasyPrivacy) or a list from an address the person gives, browser_block_update fetches the lists again, browser_block_remove removes every list and browser_block_allow lets one site through or stops that (each asks first; a download comes from the list's own server and is never shipped; the work runs in the background, ask browser_block_status for the result). KNOWN-BAD SITES: browser_badsites_status shows the list of dangerous sites the browser refuses to open (free); browser_badsites_add and browser_badsites_remove change it, browser_badsites_set switches it and browser_badsites_download adds a list such as urlhaus from its own server or an https address the person gives (each asks first; nothing is shipped). browser_certificate_view shows the certificate a site presents, its dates, names and whether it is trusted, with warnings (free; it only does the handshake). HOME LAYOUT: home_layout_list shows the groups (free); home_layout_group makes, renames, deletes a group of the person's own or resets the layout (asks first); an administrator can also use it to set or clear the default layout for new accounts.";

pub const TOOLS: [&str; 32] = ["browser_badsites_status", "browser_badsites_set", "browser_badsites_add", "browser_badsites_remove", "browser_badsites_download", "browser_certificate_view", "displays_status", "displays_look_again", "displays_size_set", "pointer_speed_status", "pointer_speed_set", "browser_block_status", "browser_block_set", "browser_block_download", "browser_block_update", "browser_block_remove", "browser_block_allow", "keyboard_status", "keyboard_set", "time_status", "time_set", "timezone_detect", "clock_face_set", "browser_headers_list", "browser_headers_enable", "browser_headers_delete", "browser_plugins_list", "browser_plugin_add", "browser_plugin_enable", "browser_plugin_remove", "home_layout_list", "home_layout_group"];

pub fn kb_describe(k: &KeyboardSettings) -> String {
    let on = |o: Option<bool>, d: bool| if o.unwrap_or(d) { "on" } else { "off" };
    format!(
        "Input profile: {}. Function keys: {}. Key repeat: delay {} ms, rate {} per second (0 = the kernel's own). Trackpad tap: {}, natural scrolling: {}, three-finger drag: {}. Home swipe between groups: {} ({} fingers on a touchpad, one finger on a touch screen). Two and three fingers on a touch screen turn the groups of Home: {}. Scroll speed: {}%, wheel lines: {}, wheel natural: {}, smooth: {}, momentum: {}. Touch Bar: {}. ISO fix: {}, swap Option/Command: {}. On-screen keyboard button: {}.",
        iyakki_shared::inputprofile::label(&k.profile),
        if k.fn_mode.is_empty() { "as the kernel has it" } else { &k.fn_mode },
        k.repeat_delay_ms,
        k.repeat_rate,
        on(k.trackpad_tap, true),
        on(k.trackpad_natural, true),
        on(k.three_finger_drag, false),
        on(k.home_swipe, true),
        k.home_swipe_fingers_n(),
        on(k.touch_multi_swipe, true),
        k.scroll().speed_pct,
        k.scroll().wheel_lines,
        on(k.wheel_natural, false),
        on(k.scroll_smooth, true),
        on(k.scroll_momentum, true),
        if k.touchbar.is_empty() { "default" } else { &k.touchbar },
        on(k.iso_layout, false),
        on(k.swap_opt_cmd, false),
        // F-SDK-2462: the words the person uses, not the stored ones
        match k.osk_button.as_str() {
            "on" => "always",
            "off" => "never",
            _ => "automatic",
        }
    )
}

pub fn pointer_describe(k: &KeyboardSettings) -> String {
    let (m, t) = k.pointer_speeds();
    format!("Mouse speed: {m}%. Touchpad speed: {t}% (100 is the default; the range is 25 to 300).")
}

/// The keyboard settings with the pointer speeds from the arguments; 0 and values outside 25..=300 are refused.
pub fn pointer_apply_args(mut k: KeyboardSettings, a: &Value) -> Result<KeyboardSettings, String> {
    let num = |key: &str| a.get(key).map(|v| v.as_u64().filter(|n| *n >= 25 && *n <= 300).ok_or_else(|| format!("{key} must be a whole number from 25 to 300")));
    if num("mouse_pct").is_none() && num("touchpad_pct").is_none() {
        return Err("say `mouse_pct` and/or `touchpad_pct` (25 to 300)".into());
    }
    if let Some(n) = num("mouse_pct") {
        k.pointer_speed_pct = n? as u32;
    }
    if let Some(n) = num("touchpad_pct") {
        k.touchpad_speed_pct = n? as u32;
    }
    k.validate()?;
    Ok(k)
}

pub fn pointer_entries(env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let e = env.clone();
        v.push(Entry::read("Keyboard", "pointer_speed_status", "Show how fast the mouse and the touchpad move, in percent.", no_args(), move |_| Ok(pointer_describe(&e.settings.lock().map_err(|_| "settings are busy".to_string())?.get().keyboard))).admin());
    }
    {
        let (e, e2, e3) = (env.clone(), env.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "mouse_pct": {"type": "integer", "description": "mouse pointer speed in percent, 25 to 300 (100 is the default)"},
            "touchpad_pct": {"type": "integer", "description": "touchpad pointer speed in percent, 25 to 300 (100 is the default)"}}});
        v.push(
            Entry::change("Keyboard", "pointer_speed_set", "Change how fast the mouse and/or the touchpad pointer moves (25 to 300 percent); saved for this computer and applied at once. The person approves a card first.", schema, |a| {
                let names: Vec<&str> = ["mouse_pct", "touchpad_pct"].into_iter().filter(|k| a.get(*k).is_some()).collect();
                format!("Change the pointer speed ({})", names.join(", "))
            }, move |a| {
                let mut store = e.settings.lock().map_err(|_| "settings are busy".to_string())?;
                let next = pointer_apply_args(store.get().keyboard.clone(), a)?;
                let n2 = next.clone();
                store.update(|s| s.keyboard = n2).map_err(|x| x.to_string())?;
                drop(store);
                let (m, t) = next.pointer_speeds();
                e.audit("settings.pointer_speed", &format!("chat: mouse={m} touchpad={t}"));
                let (mouse, pad) = next.pointer_speeds();
                crate::live_input::request_pointer_speed(mouse, pad);
                Ok(format!("Saved and applied. {}", pointer_describe(&next)))
            })
            .with_preview(move |a| {
                let now = e2.settings.lock().map(|s| s.get().keyboard.clone()).unwrap_or_default();
                match pointer_apply_args(now.clone(), a) {
                    Ok(n) => format!("Now: {}\nAfter: {}", pointer_describe(&now), pointer_describe(&n)),
                    Err(x) => format!("Cannot change it: {x}"),
                }
            })
            .with_refusal(move |a| {
                let now = e3.settings.lock().map(|s| s.get().keyboard.clone()).unwrap_or_default();
                pointer_apply_args(now, a).err()
            })
            .admin(),
        );
    }
    v
}

pub fn kb_apply_args(mut k: KeyboardSettings, a: &Value) -> Result<KeyboardSettings, String> {
    let text = |key: &str| a.get(key).and_then(Value::as_str);
    let num = |key: &str| a.get(key).and_then(Value::as_u64).map(|n| n as u32);
    let flag = |key: &str| a.get(key).and_then(Value::as_bool);
    if let Some(p) = text("profile") {
        k.profile = if p == "automatic" { String::new() } else { p.to_string() };
    }
    if let Some(m) = text("fn_mode") {
        k.fn_mode = if m == "kernel" { String::new() } else { m.to_string() };
    }
    if let Some(n) = num("repeat_delay_ms") {
        k.repeat_delay_ms = n;
    }
    if let Some(n) = num("repeat_rate") {
        k.repeat_rate = n;
    }
    if let Some(n) = num("scroll_speed_pct") {
        k.scroll_speed_pct = n;
    }
    if let Some(n) = num("wheel_lines") {
        k.wheel_lines = n;
    }
    if let Some(b) = flag("trackpad_tap") {
        k.trackpad_tap = Some(b);
    }
    if let Some(b) = flag("trackpad_natural") {
        k.trackpad_natural = Some(b);
    }
    if let Some(b) = flag("three_finger_drag") {
        k.three_finger_drag = Some(b);
    }
    if let Some(b) = flag("home_swipe") {
        k.home_swipe = Some(b);
    }
    if let Some(v) = a.get("touch_multi_swipe") {
        k.touch_multi_swipe = Some(v.as_bool().ok_or("touch_multi_swipe must be true or false")?);
    }
    if let Some(n) = a.get("home_swipe_fingers") {
        k.home_swipe_fingers = match n.as_u64() {
            Some(2) => 2,
            Some(3) => 3,
            _ => return Err("home_swipe_fingers must be 2 or 3".into()),
        };
    }
    if let Some(b) = flag("wheel_natural") {
        k.wheel_natural = Some(b);
    }
    if let Some(b) = flag("scroll_smooth") {
        k.scroll_smooth = Some(b);
    }
    if let Some(b) = flag("scroll_momentum") {
        k.scroll_momentum = Some(b);
    }
    if let Some(t) = text("touchbar") {
        k.touchbar = if t == "default" { String::new() } else { t.to_string() };
    }
    // F-SDK-2462: automatic, on or off (the person's words; the stored words are "", "on", "off")
    if let Some(t) = text("osk_button") {
        k.osk_button = match t {
            "automatic" => String::new(),
            "on" | "off" => t.to_string(),
            _ => return Err("osk_button must be automatic, on or off".into()),
        };
    }
    k.validate()?;
    Ok(k)
}

pub const KB_KEYS: [&str; 17] = ["osk_button","profile", "fn_mode", "repeat_delay_ms", "repeat_rate", "scroll_speed_pct", "wheel_lines", "trackpad_tap", "trackpad_natural", "three_finger_drag", "home_swipe", "home_swipe_fingers", "touch_multi_swipe", "wheel_natural", "scroll_smooth", "scroll_momentum", "touchbar"];

pub fn keyboard_entries(env: &Env, core: Arc<dyn Core>) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let e = env.clone();
        v.push(Entry::read("Keyboard", "keyboard_status", "Show the keyboard, key repeat, trackpad and scrolling choices.", no_args(), move |_| Ok(kb_describe(&e.settings.lock().map_err(|_| "settings are busy".to_string())?.get().keyboard))).admin());
    }
    {
        let (e, e2, e3) = (env.clone(), env.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "profile": {"type": "string", "enum": ["automatic", "mac", "pc"]},
            "fn_mode": {"type": "string", "enum": ["kernel", "media", "fkeys", "auto"], "description": FN_MODES.join(",")},
            "repeat_delay_ms": {"type": "integer", "description": "100 to 2000, 0 = the kernel's own"},
            "repeat_rate": {"type": "integer", "description": "2 to 60 per second, 0 = the kernel's own"},
            "scroll_speed_pct": {"type": "integer", "description": "50 to 300"},
            "wheel_lines": {"type": "integer", "description": "1 to 10"},
            "trackpad_tap": {"type": "boolean"}, "trackpad_natural": {"type": "boolean"}, "three_finger_drag": {"type": "boolean"}, "home_swipe": {"type": "boolean", "description": "a sideways swipe moves between the groups of Home"}, "home_swipe_fingers": {"type": "integer", "enum": [2, 3], "description": "touchpad fingers for the Home swipe"}, "touch_multi_swipe": {"type": "boolean", "description": "two and three fingers moving sideways on a touch screen turn the groups of Home (on unless turned off)"}, "wheel_natural": {"type": "boolean"}, "scroll_smooth": {"type": "boolean"}, "scroll_momentum": {"type": "boolean"},
            "osk_button": {"type": "string", "enum": ["automatic", "on", "off"], "description": "when the small on-screen keyboard button is offered: automatic (only with a touch screen), on (always) or off (never)"},
            "touchbar": {"type": "string", "enum": ["default", "off", "keys", "strip"], "description": TOUCHBAR_CHOICES.join(",")}}});
        v.push(
            Entry::change("Keyboard", "keyboard_set", "Change the keyboard, key repeat, trackpad and scrolling choices you name; they are saved and applied at once. The person approves a card first.", schema, |a| {
                let names: Vec<&str> = KB_KEYS.iter().copied().filter(|k| a.get(*k).is_some()).collect();
                format!("Change the keyboard choices ({})", names.join(", "))
            }, move |a| {
                if !KB_KEYS.iter().any(|k| a.get(*k).is_some()) {
                    return Err(format!("say at least one of: {}", KB_KEYS.join(", ")));
                }
                let mut store = e.settings.lock().map_err(|_| "settings are busy".to_string())?;
                let next = kb_apply_args(store.get().keyboard.clone(), a)?;
                let n2 = next.clone();
                store.update(|s| s.keyboard = n2).map_err(|x| x.to_string())?;
                drop(store);
                e.audit("settings.keyboard", &format!("chat: {}", KB_KEYS.iter().filter(|k| a.get(**k).is_some()).copied().collect::<Vec<_>>().join(",")));
                match crate::live_input::apply_keyboard(core.host(), &next) {
                    Ok(()) => Ok(format!("Saved and applied. {}", kb_describe(&next))),
                    Err(x) => Ok(format!("Saved, but not applied now: {x}. {}", kb_describe(&next))),
                }
            })
            .with_preview(move |a| {
                let now = e2.settings.lock().map(|s| s.get().keyboard.clone()).unwrap_or_default();
                match kb_apply_args(now.clone(), a) {
                    Ok(n) => format!("Now: {}\nAfter: {}", kb_describe(&now), kb_describe(&n)),
                    Err(x) => format!("Cannot change it: {x}"),
                }
            })
            .with_refusal(move |a| {
                let now = e3.settings.lock().map(|s| s.get().keyboard.clone()).unwrap_or_default();
                kb_apply_args(now, a).err()
            })
            .admin(),
        );
    }
    v
}

pub fn time_describe(t: &iyakki_shared::settings::TimeSettings, face: (bool, bool)) -> String {
    format!(
        "Time zone: {}{}. Clock set from the network: {}. Time server: {}. This person's clock: {}{}.",
        if t.zone.is_empty() { "what the machine has" } else { &t.zone },
        if t.zone_auto { " (detected automatically)" } else { "" },
        if t.no_ntp { "no" } else { "yes" },
        if t.ntp_server.is_empty() { "the built-in ones" } else { &t.ntp_server },
        if face.0 { "12-hour" } else { "24-hour" },
        if face.1 { " with seconds" } else { "" }
    )
}

pub fn time_entries(env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let e = env.clone();
        v.push(Entry::read("Time", "time_status", "Show the time zone, whether the clock is set from the network, the time server, and this person's own clock face.", no_args(), move |_| {
            let t = e.settings.lock().map_err(|_| "settings are busy".to_string())?.get().time.clone();
            Ok(time_describe(&t, iyakki_uikit::uisize::load_clock(&e.dir, &e.user)))
        }));
    }
    {
        let (e, e2) = (env.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "zone": {"type": "string", "description": "A zone name such as Europe/Paris, or empty for what the machine says. Choosing one switches automatic detection off."},
            "zone_auto": {"type": "boolean", "description": "Detect the zone from the public IP address (asks an internet service)."},
            "set_from_network": {"type": "boolean"},
            "ntp_server": {"type": "string", "description": "A host name, or empty for the built-in ones."}}});
        let check = |a: &Value| -> Result<(), String> {
            if let Some(z) = a.get("zone").and_then(Value::as_str) {
                if !z.is_empty() && !iyakki_clock::zone_names().iter().any(|n| n == z) {
                    return Err(format!("{z} is not a time zone name (like Europe/Paris)"));
                }
            }
            if !["zone", "zone_auto", "set_from_network", "ntp_server"].iter().any(|k| a.get(*k).is_some()) {
                return Err("say `zone`, `zone_auto`, `set_from_network` or `ntp_server`".into());
            }
            Ok(())
        };
        v.push(
            Entry::change("Time", "time_set", "Change the machine's time zone, automatic zone detection, network time or time server. The person approves a card first.", schema, |a| format!("Change the time settings ({})", ["zone", "zone_auto", "set_from_network", "ntp_server"].iter().filter(|k| a.get(**k).is_some()).copied().collect::<Vec<_>>().join(", ")), move |a| {
                check(a)?;
                let mut store = e.settings.lock().map_err(|_| "settings are busy".to_string())?;
                store
                    .update(|s| {
                        if let Some(z) = a.get("zone").and_then(Value::as_str) {
                            s.time.zone = z.to_string();
                            s.time.zone_auto = false;
                        }
                        if let Some(b) = a.get("zone_auto").and_then(Value::as_bool) {
                            s.time.zone_auto = b;
                        }
                        if let Some(b) = a.get("set_from_network").and_then(Value::as_bool) {
                            s.time.no_ntp = !b;
                        }
                        if let Some(h) = a.get("ntp_server").and_then(Value::as_str) {
                            s.time.ntp_server = h.trim().to_string();
                        }
                    })
                    .map_err(|x| x.to_string())?;
                let t = store.get().time.clone();
                drop(store);
                iyakki_clock::set_chosen_zone(&t.zone);
                e.audit("settings.time", &format!("chat: zone={} auto={} no_ntp={}", t.zone, t.zone_auto, t.no_ntp));
                Ok(time_describe(&t, iyakki_uikit::uisize::load_clock(&e.dir, &e.user)))
            })
            .with_refusal(move |a| check(a).err())
            .admin(),
        );
        let _ = e2;
    }
    {
        let e = env.clone();
        let schema = json!({"type": "object", "properties": {"hour12": {"type": "boolean"}, "seconds": {"type": "boolean"}}});
        v.push(Entry::change("Time", "clock_face_set", "Change this person's own clock: 12-hour with AM/PM, and seconds in the top bar. The person approves a card first.", schema, |_| "Change the clock face".into(), move |a| {
            if a.get("hour12").is_none() && a.get("seconds").is_none() {
                return Err("say `hour12` or `seconds`".into());
            }
            let (h, s) = iyakki_uikit::uisize::load_clock(&e.dir, &e.user);
            let (h, s) = (a.get("hour12").and_then(Value::as_bool).unwrap_or(h), a.get("seconds").and_then(Value::as_bool).unwrap_or(s));
            iyakki_uikit::uisize::save_clock(&e.dir, &e.user, h, s);
            e.audit("settings.time.clock", &format!("hour12={h} seconds={s}"));
            Ok(format!("The clock is {}{}.", if h { "12-hour" } else { "24-hour" }, if s { " with seconds" } else { "" }))
        }));
    }
    v
}

/// `timezone_detect`: look the zone up from the public IP address now (the same lookup as Settings, Time, Detect now). It asks first, switches
/// Detect automatically on (a zone is only applied while it is on) and returns at once; the result is read with `time_status`.
pub fn timezone_detect_entry(env: &Env, b0: Arc<dyn iyakki_agent_api::B0Services>) -> Entry {
    let e = env.clone();
    Entry::change("Time", "timezone_detect", "Look the time zone up from this network's public IP address (it contacts an internet service) and switch Detect automatically on. The person approves a card first. Read the result with time_status.", json!({"type": "object", "properties": {}}), |_| "Detect the time zone from the public IP address".into(), move |_| {
        {
            let mut store = e.settings.lock().map_err(|_| "settings are busy".to_string())?;
            store.update(|s| s.time.zone_auto = true).map_err(|x| x.to_string())?;
        }
        e.audit("settings.time.detect", "chat");
        if b0.tz_refresh_in_background(true, Arc::new(|z: &str| iyakki_clock::set_chosen_zone(z))) {
            Ok("Looking up the time zone. Ask time_status in a moment for the result.".to_string())
        } else {
            Ok("A lookup is already running. Ask time_status in a moment for the result.".to_string())
        }
    })
    .admin()
}

pub fn header_entries(env: &Env, agent: Arc<dyn iyakki_agent_api::AgentApi>, values: Arc<dyn Values>) -> Vec<Entry> {
    let path = super::browser_headers::rules_path_for(&env.dir, &env.user);
    let store = agent.browser_headers().open(&path, values);
    let find = |s: &dyn HeaderRuleStore, which: &str| -> Result<iyakki_shared::browserheaders::HeaderRule, String> {
        let rules = s.list();
        rules.iter().find(|r| r.id == which).or_else(|| rules.iter().find(|r| r.name.eq_ignore_ascii_case(which))).cloned().ok_or_else(|| format!("There is no header rule {which}; call browser_headers_list"))
    };
    let mut v = Vec::new();
    {
        let s = store.clone();
        v.push(Entry::read("Browser", "browser_headers_list", "List the browser's custom request headers: name, header, sites, on or off. Values are never shown.", no_args(), move |_| {
            let rules = s.list();
            if rules.is_empty() {
                return Ok("No custom header rules.".into());
            }
            Ok(rules.iter().map(|r| format!("{} [{}]: {}: {} -> {}{}{} ({})", r.name, r.id, r.header, iyakki_agent_api::HEADER_MASK, if r.domains.is_empty() { "-" } else { &r.domains }, if r.prefix.is_empty() { String::new() } else { format!(" below {}", r.prefix) }, if r.path_regex.is_empty() { String::new() } else { format!(" path {}", r.path_regex) }, if r.enabled { "on" } else { "off" })).collect::<Vec<_>>().join("\n"))
        }));
    }
    let sel = json!({"type": "object", "properties": {"rule": {"type": "string", "description": "The rule's id or name from browser_headers_list."}}, "required": ["rule"]});
    {
        let (s, e) = (store.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"rule": {"type": "string"}, "on": {"type": "boolean"}}, "required": ["rule", "on"]});
        v.push(Entry::change("Browser", "browser_headers_enable", "Turn one custom request header rule on or off. The person approves a card first.", schema, |a| format!("Turn the header rule {} {}", a["rule"].as_str().unwrap_or("?"), if a["on"].as_bool() == Some(false) { "off" } else { "on" }), move |a| {
            let r = find(s.as_ref(), &arg_str(a, "rule")?)?;
            let on = arg_bool(a, "on")?;
            s.set_enabled(&r.id, on)?;
            e.audit("settings.browser.headers", &format!("Custom header rule \u{201C}{}\u{201D} {}", r.name, if on { "turned on" } else { "turned off" }));
            Ok(format!("{} is {}.", r.name, if on { "on" } else { "off" }))
        }));
    }
    {
        let (s, e) = (store, env.clone());
        v.push(Entry::change("Browser", "browser_headers_delete", "Delete one custom request header rule and its value in the vault. The person approves a card first.", sel, |a| format!("Delete the header rule {}", a["rule"].as_str().unwrap_or("?")), move |a| {
            let r = find(s.as_ref(), &arg_str(a, "rule")?)?;
            s.delete(&r.id)?;
            e.audit("settings.browser.headers", &format!("Custom header rule \u{201C}{}\u{201D} deleted", r.name));
            Ok(format!("Deleted {}.", r.name))
        }));
    }
    v
}

/// Browser plug-ins (F-BROW-90): the person's own scripts, style sheets and User-Agent for the full engine. None until one is added; adding,
/// switching on or off and removing each ask first.
pub fn plugin_entries(env: &Env) -> Vec<Entry> {
    use iyakki_shared::browserplugins::{self as bp, Kind, Plugin, PluginStore};
    let path = super::browser_plugins::path_for(&env.dir, &env.user);
    let mut v = Vec::new();
    {
        let path = path.clone();
        v.push(Entry::read("Browser", "browser_plugins_list", "List the browser's plug-ins (your own scripts, style sheets and User-Agent for the full web engine): name, kind, sites, on or off. There are none until one is added.", no_args(), move |_| {
            let list = PluginStore::open(&path).list();
            if list.is_empty() {
                return Ok("No browser plug-ins.".into());
            }
            Ok(list.iter().map(|p| format!("{} [{}]: {}{} ({}, {} bytes)", p.name, p.id, p.kind.word(), if p.sites.is_empty() { String::new() } else { format!(" on {}", p.sites.join(", ")) }, if p.enabled { "on" } else { "off" }, p.body.len())).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        let (path, e) = (path.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "name": {"type": "string", "description": "A short name."},
            "kind": {"type": "string", "enum": ["script", "style", "user_agent"]},
            "sites": {"type": "array", "items": {"type": "string"}, "description": "Sites a script or style runs on, such as example.com or *.example.com (never every site). Leave out for a user_agent."},
            "text": {"type": "string", "description": "The script, the style sheet, or the User-Agent string."},
            "at_end": {"type": "boolean", "description": "Scripts and styles: run at the end of the page instead of the start."}
        }, "required": ["name", "kind", "text"]});
        v.push(Entry::change("Browser", "browser_plugin_add", "Add a browser plug-in (a script or style for named sites, or a User-Agent). It starts off; browser_plugin_enable turns it on. Works in the full web engine once its helper has the plug-in hooks. The person approves a card first.", schema, |a| format!("Add the browser plug-in {} ({})", a["name"].as_str().unwrap_or("?"), a["kind"].as_str().unwrap_or("?")), move |a| {
            let kind = Kind::parse(&arg_str(a, "kind")?).ok_or("kind is script, style or user_agent")?;
            let sites: Vec<String> = a.get("sites").and_then(|s| s.as_array()).map(|s| s.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let p = Plugin { id: String::new(), name: arg_str(a, "name")?, kind, sites, body: arg_str(a, "text")?, at_end: a.get("at_end").and_then(Value::as_bool).unwrap_or(false), enabled: false };
            let store = PluginStore::open(&path);
            let p = store.add(p)?;
            e.audit("settings.browser.plugins", &format!("Browser plug-in \u{201C}{}\u{201D} ({}) added, off", p.name, p.kind.word()));
            Ok(format!("Added {} [{}], off. Turn it on with browser_plugin_enable.", p.name, p.id))
        }));
    }
    let schema = json!({"type": "object", "properties": {"plugin": {"type": "string", "description": "The plug-in's id or name from browser_plugins_list."}, "on": {"type": "boolean"}}, "required": ["plugin", "on"]});
    {
        let (path, e) = (path.clone(), env.clone());
        v.push(Entry::change("Browser", "browser_plugin_enable", "Turn one browser plug-in on or off (a script or style then runs on the sites it names; a User-Agent applies to every site, one at a time). The person approves a card first.", schema, |a| format!("Turn the browser plug-in {} {}", a["plugin"].as_str().unwrap_or("?"), if a["on"].as_bool() == Some(false) { "off" } else { "on" }), move |a| {
            let store = PluginStore::open(&path);
            let p = store.find(&arg_str(a, "plugin")?).ok_or_else(|| "There is no such plug-in; call browser_plugins_list".to_string())?;
            let on = arg_bool(a, "on")?;
            store.set_enabled(&p.id, on)?;
            bp::activate(store.list());
            e.audit("settings.browser.plugins", &format!("Browser plug-in \u{201C}{}\u{201D} {}", p.name, if on { "turned on" } else { "turned off" }));
            Ok(format!("{} is {}.", p.name, if on { "on" } else { "off" }))
        }));
    }
    {
        let e = env.clone();
        let sel = json!({"type": "object", "properties": {"plugin": {"type": "string", "description": "The plug-in's id or name from browser_plugins_list."}}, "required": ["plugin"]});
        v.push(Entry::change("Browser", "browser_plugin_remove", "Remove one browser plug-in. The person approves a card first.", sel, |a| format!("Remove the browser plug-in {}", a["plugin"].as_str().unwrap_or("?")), move |a| {
            let store = PluginStore::open(&path);
            let p = store.find(&arg_str(a, "plugin")?).ok_or_else(|| "There is no such plug-in; call browser_plugins_list".to_string())?;
            store.remove(&p.id)?;
            bp::activate(store.list());
            e.audit("settings.browser.plugins", &format!("Browser plug-in \u{201C}{}\u{201D} removed", p.name));
            Ok(format!("Removed {}.", p.name))
        }));
    }
    v
}

/// Settings -> Display: how the connected displays look to the kernel (free) and "Look again" (free: it only asks the kernel to read the
/// displays again, a few times in the background; nothing is switched off or changed).
pub fn display_entries(env: &Env, sys_drm: std::path::PathBuf) -> Vec<Entry> {
    let (a, b, c) = (sys_drm.clone(), sys_drm.clone(), sys_drm);
    let e = env.clone();
    let schema = json!({"type": "object", "properties": {"display": {"type": "string", "description": "the connector's name from displays_status, for example HDMI-A-1 or eDP-1"}, "width": {"type": "integer"}, "height": {"type": "integer"}}, "required": ["display", "width", "height"]});
    vec![
        Entry::read("Display", "displays_status", "Show the connected displays and whether the list of sizes each one offers matches what the display says it can do.", no_args(), move |_| Ok(crate::display::status_text(&a))),
        Entry::read("Display", "displays_look_again", "Ask the computer to read the connected displays again (use it when a display shows a smaller size than it can do). It retries a few times in the background and draws at the best size by itself. Changes nothing else.", no_args(), move |_| {
            let line = crate::display::look_again(&b);
            Ok(format!("Looking at the displays again: {line}. A display that now offers a bigger size is used within about fifteen seconds."))
        }),
        Entry::change("Display", "displays_size_set", "Choose the resolution of a connected display from the sizes it offers (displays_status names the display; its sizes are listed in Settings, Displays). The choice is kept for the person and used the next time the shell drives that display; with one screen that needs Screen features set to Always on, which this turns on. Administrators only. The person approves a card first.", schema, |a| format!("Set the size of {} to {}x{}", a["display"].as_str().unwrap_or("?"), a["width"].as_i64().unwrap_or(0), a["height"].as_i64().unwrap_or(0)), move |a| {
            if !e.admin {
                return Err("Only an administrator changes the screen's resolution.".into());
            }
            let name = a.get("display").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let (w, h) = (a.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32, a.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32);
            let conns = crate::display::read_connectors(&c);
            let live: Vec<_> = conns.iter().filter(|x| x.connected).collect();
            let conn = live.iter().find(|x| x.name.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("there is no connected display `{name}` (connected: {})", live.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ")))?;
            let mut sizes: Vec<(u32, u32)> = conn.modes.iter().map(|m| (m.0, m.1)).collect();
            sizes.sort();
            sizes.dedup();
            if !sizes.contains(&(w, h)) {
                return Err(format!("{} does not offer {w}x{h}; it offers {}", conn.name, sizes.iter().rev().map(|s| format!("{}x{}", s.0, s.1)).collect::<Vec<_>>().join(", ")));
            }
            let sw = crate::memgate::read_switch(&e.dir);
            if sw == crate::memgate::Switch::Off {
                return Err("Screen features are switched off on this computer; switch them to Automatic or Always on in Settings, Displays first.".into());
            }
            let mut cfg = crate::display::outputs::load(&e.dir, &e.user);
            cfg.set_mode(&conn.name, (w, h));
            crate::display::outputs::save(&e.dir, &e.user, &cfg).map_err(|x| format!("the choice could not be saved: {x}"))?;
            let note = if live.len() < 2 && sw != crate::memgate::Switch::On {
                crate::memgate::write_switch(&e.dir, crate::memgate::Switch::On).map_err(|x| format!("Screen features could not be turned on: {x}"))?;
                " Screen features is now Always on so that the shell drives this screen itself."
            } else {
                ""
            };
            e.audit("settings.display.resolution", &format!("{} {w}x{h}", conn.name));
            Ok(format!("Saved: {} at {w}x{h}.{note} It is used the next time the shell starts driving this display (the next start or sign-in).", conn.name))
        }),
    ]
}

pub fn layout_entries(env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let e = env.clone();
        v.push(Entry::read("HomeLayout", "home_layout_list", "List the Home screen groups: the built-in ones and the person's own, with how many tiles were moved into each.", no_args(), move |_| {
            let l = Layout::load(&e.dir, &e.user);
            let mut out: Vec<String> = BUILTIN.iter().map(|(id, label)| format!("{label} [{id}] (built in, {} moved here)", l.count_in(id))).collect();
            out.extend(l.groups.iter().map(|g| format!("{} [{}] ({} tiles)", g.label, g.id, l.count_in(&g.id))));
            Ok(out.join("\n"))
        }));
    }
    {
        let e = env.clone();
        let schema = json!({"type": "object", "properties": {"action": {"type": "string", "enum": ["create", "rename", "delete", "reset", "set_default_for_new_accounts", "clear_default_for_new_accounts"], "description": "reset puts every tile back in its own group. The last two are for administrators: make the current layout the default for accounts that have no layout yet, or remove that default."}, "name": {"type": "string", "description": "The group's name (create), or its new name (rename). Up to 16 characters."}, "group": {"type": "string", "description": "The group's id or name (rename, delete)."}}, "required": ["action"]});
        v.push(Entry::change("HomeLayout", "home_layout_group", "Make, rename or delete a Home screen group of the person's own, or reset the whole layout. Built-in groups stay. The person approves a card first.", schema, |a| format!("Home layout: {} {}", a["action"].as_str().unwrap_or("change"), a.get("name").or(a.get("group")).and_then(Value::as_str).unwrap_or("")), move |a| {
            let mut l = Layout::load(&e.dir, &e.user);
            let msg = match arg_str(a, "action")?.as_str() {
                "create" => {
                    let name = arg_str(a, "name")?;
                    l.create_group(&name)?;
                    format!("Made the group {name}.")
                }
                "rename" => {
                    let id = l.find(&arg_str(a, "group")?).ok_or("There is no such group")?;
                    let name = arg_str(a, "name")?;
                    l.rename_group(&id, &name)?;
                    format!("Renamed to {name}.")
                }
                "delete" => {
                    let id = l.find(&arg_str(a, "group")?).ok_or("There is no such group")?;
                    let n = l.delete_group(&id)?;
                    e.audit("layout.group.delete", &id);
                    format!("Group deleted. {n} tiles went back to their own group.")
                }
                "reset" => {
                    l.reset();
                    "Every tile is back in its own group.".to_string()
                }
                "set_default_for_new_accounts" => {
                    if !e.admin {
                        return Err("Only an administrator sets the default layout for new accounts.".into());
                    }
                    if !l.save_default(&e.dir) {
                        return Err("The default layout could not be saved.".into());
                    }
                    e.audit("layout.default.set", "");
                    return Ok("This layout is now the default for new accounts.".into());
                }
                "clear_default_for_new_accounts" => {
                    if !e.admin {
                        return Err("Only an administrator clears the default layout for new accounts.".into());
                    }
                    Layout::clear_default(&e.dir);
                    e.audit("layout.default.clear", "");
                    return Ok("New accounts start with the plain layout again.".into());
                }
                other => return Err(format!("action is create, rename, delete, reset, set_default_for_new_accounts or clear_default_for_new_accounts, not {other}")),
            };
            l.save(&e.dir, &e.user);
            e.audit("layout.edit", &msg);
            Ok(msg)
        }));
    }
    v
}

/// Tests that use `CERT_FAKE` (or need it empty) take this first, so they never see each other's answer.
#[cfg(any(test, feature = "testing"))]
pub static CERT_FAKE_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The certificate chain probe the tool uses; tests put their own here so nothing touches the network.
#[cfg(any(test, feature = "testing"))]
pub static CERT_FAKE: std::sync::Mutex<Option<iyakki_proxy::certview::View>> = std::sync::Mutex::new(None);

pub fn cert_probe(host: &str, port: u16) -> Result<iyakki_proxy::certview::View, String> {
    #[cfg(any(test, feature = "testing"))]
    {
        if let Some(v) = CERT_FAKE.lock().ok().and_then(|g| g.clone()) {
            return Ok(v);
        }
        return Err(format!("{host}:{port}: tests do not use the network"));
    }
    #[allow(unreachable_code)]
    iyakki_proxy::certview::probe(host, port, iyakki_clock::now_unix() as i64)
}

/// The certificate the browser's own connection to the site was given, when it has one (F-BROW-98); tests use the same stand-in as the probe.
pub fn cert_seen(host: &str, port: u16) -> Option<Result<iyakki_proxy::certview::View, String>> {
    #[cfg(any(test, feature = "testing"))]
    {
        let _ = (host, port);
        return None;
    }
    #[allow(unreachable_code)]
    iyakki_proxy::certview::seen(host, port, iyakki_clock::now_unix() as i64)
}

/// The known-bad site list and the certificate details view (F-BROW-98).
pub fn safe_browsing_entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    use super::browser_badsites as bs;
    let mut v = Vec::new();
    {
        let c = cx.shared();
        v.push(Entry::read("Browser", "browser_badsites_status", "Show the known-bad site list: whether it is on, how many sites it holds, the first entries with their reasons, the suggested lists and what a running download says. Read only.", no_args(), move |_| {
            let list = bs::load_list(&*c);
            let mut out = vec![format!("The known-bad site list is {} and holds {} site{}.", if bs::enabled(&*c) { "on" } else { "off" }, list.len(), if list.len() == 1 { "" } else { "s" })];
            for (h, r) in list.entries(20) {
                out.push(if r.is_empty() { format!("- {h}") } else { format!("- {h}: {r}") });
            }
            if list.len() > 20 {
                out.push(format!("... and {} more", list.len() - 20));
            }
            for s in iyakki_web::badsites::SUGGESTED {
                out.push(format!("Suggested list {} [{}]: {}; licence {}. browser_badsites_download fetches it (the person approves first).", s.name, s.id, s.what, s.licence));
            }
            let job = bs::job_status();
            if !job.is_empty() {
                out.push(format!("Last download job: {job}"));
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]});
        v.push(Entry::change("Browser", "browser_badsites_set", "Switch the known-bad site list on or off. While it is on, a listed site (and every site under it) is not opened. The person approves a card first.", schema, |a| format!("Turn the known-bad site list {}", if a["on"].as_bool().unwrap_or(true) { "on" } else { "off" }), move |a| {
            let on = arg_bool(a, "on")?;
            bs::set_enabled(&*c, on);
            e.audit("settings.browser", &format!("Known-bad site list: {}.", if on { "on" } else { "off" }));
            Ok(format!("The known-bad site list is {}.", if on { "on" } else { "off" }))
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"site": {"type": "string", "description": "A site name such as example.org (without http:// or a path); every site under it is covered too"}, "reason": {"type": "string", "description": "Why it is listed (shown on the page that explains the block)"}}, "required": ["site"]});
        v.push(Entry::change("Browser", "browser_badsites_add", "Put one site on the known-bad site list: it and every site under it will not be opened and the person is told why. The person approves a card first.", schema, |a| format!("Never open {} (known-bad site list)", a["site"].as_str().unwrap_or("?")), move |a| {
            let site = arg_str(a, "site")?;
            let reason = a["reason"].as_str().unwrap_or("").trim().to_string();
            let h = bs::add(&*c, &site, &reason)?;
            e.audit("settings.browser", &format!("Known-bad site list: added {h}"));
            Ok(format!("{h} is on the known-bad site list; it and the sites under it will not open."))
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"site": {"type": "string", "description": "The site name as listed, or 'all' to empty the list"}}, "required": ["site"]});
        v.push(Entry::change("Browser", "browser_badsites_remove", "Take one site off the known-bad site list (or empty the list with site all). The person approves a card first.", schema, |a| format!("Take {} off the known-bad site list", a["site"].as_str().unwrap_or("?")), move |a| {
            let site = arg_str(a, "site")?;
            if site.trim().eq_ignore_ascii_case("all") {
                let n = bs::clear(&*c);
                e.audit("settings.browser", "Known-bad site list: emptied");
                return Ok(format!("The known-bad site list is empty ({n} removed)."));
            }
            if bs::remove(&*c, &site) {
                e.audit("settings.browser", &format!("Known-bad site list: removed {site}"));
                Ok(format!("{} is off the known-bad site list.", site.trim()))
            } else {
                Err(format!("{} is not on the list (a site covered only through a parent site is removed by naming the parent)", site.trim()))
            }
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"list": {"type": "string", "description": "urlhaus (suggested), or leave out and give url"}, "url": {"type": "string", "description": "Instead of list: an https address of a text list (one site per line, or a hosts file)"}}});
        let describe = |a: &Value| match (a["url"].as_str(), a["list"].as_str()) {
            (Some(u), _) if !u.is_empty() => format!("Download the known-bad site list at {u}"),
            (_, Some(l)) => format!("Download the known-bad site list {l} from its own server"),
            _ => "Download a known-bad site list".to_string(),
        };
        v.push(Entry::change("Browser", "browser_badsites_download", "Download a list of dangerous sites and add them to the known-bad site list: urlhaus (the suggested one) or an https address; at most 16 MB, it runs in the background. Lines that name one file (a full address) are skipped. The person approves a card first.", schema, describe, move |a| {
            let url = a["url"].as_str().map(str::trim).filter(|u| !u.is_empty());
            let (addr, what) = match (url, a["list"].as_str().map(str::trim).filter(|l| !l.is_empty())) {
                (Some(u), _) => {
                    if !u.starts_with("https://") {
                        return Err("The address must start with https://".into());
                    }
                    (u.to_string(), format!("the list at {u}"))
                }
                (None, Some(id)) => {
                    let s = iyakki_web::badsites::SUGGESTED.iter().find(|s| s.id == id || s.name.eq_ignore_ascii_case(id)).ok_or_else(|| "The list is urlhaus, or give an https address as url".to_string())?;
                    (s.url.to_string(), s.name.to_string())
                }
                (None, None) => return Err("Say which list (urlhaus) or give an https address as url".into()),
            };
            e.audit("settings.browser", &format!("Known-bad site list: downloading {what} (by chat)"));
            if bs::start_download(bs::list_path(&*c), bs::source(&*c), addr) {
                Ok(format!("Downloading {what} in the background; browser_badsites_status shows the result."))
            } else {
                Err("A list download is already running.".into())
            }
        }));
    }
    {
        let c = cx.shared();
        let schema = json!({"type": "object", "properties": {"host": {"type": "string", "description": "The site name, for example www.example.org"}, "port": {"type": "integer", "description": "Default 443"}}, "required": ["host"]});
        v.push(Entry::read("Browser", "browser_certificate_view", "Show the certificate a site presents: who it was issued to and by, its dates, fingerprint, whether its names fit the address and whether it leads to a trusted authority, with warnings. It connects to the site and does only the TLS handshake (nothing is requested or sent). Subject to the account's list of allowed sites.", schema, move |a| {
            let host = arg_str(a, "host")?.trim().trim_end_matches('.').to_ascii_lowercase();
            if host.is_empty() || host.len() > 253 || !host.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_')) {
                return Err("That is not a site name (write it like www.example.org)".into());
            }
            let port = a["port"].as_u64().unwrap_or(443);
            if port == 0 || port > 65535 {
                return Err("The port must be 1 to 65535".into());
            }
            if !c.policy().allows_host(&host) {
                return Err(format!("Your account may not open pages from {host}."));
            }
            Ok(cert_probe(&host, port as u16)?.text())
        }));
    }
    v
}

pub fn block_entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    use super::browser_block as bb;
    let mut v = Vec::new();
    {
        let c = cx.shared();
        v.push(Entry::read("Browser", "browser_block_status", "Show the browser's ads and trackers blocking: the switch, each downloaded filter list (rules, age, licence, source), the sites allowed, and what a running download says. Read only.", no_args(), move |_| {
            let (cfg, lists, now) = (bb::load(&*c), bb::store(&*c).list(), bb::now_secs());
            let mut out = vec![format!("Blocking ads and trackers is {}.", if cfg.enabled { "on" } else { "off" })];
            if lists.is_empty() {
                out.push("No filter list is downloaded, so nothing is blocked. browser_block_download fetches one (the person approves first).".into());
            }
            for m in &lists {
                let from = if m.url.is_empty() { "a file the person chose".to_string() } else { iyakki_sec::url_host(&m.url).unwrap_or_else(|| "an address".into()) };
                out.push(format!("{} [{}]{}: {} rules, {}, licence {}, from {from}", m.name, m.id, if m.enabled { "" } else { " (off)" }, m.rules, bb::ago(m.updated, now), m.licence));
            }
            if !cfg.allow.is_empty() {
                out.push(format!("Allowed sites: {}.", cfg.allow.iter().cloned().collect::<Vec<_>>().join(", ")));
            }
            let job = bb::job_status();
            if !job.is_empty() {
                out.push(format!("Last download job: {job}"));
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]});
        v.push(Entry::change("Browser", "browser_block_set", "Switch blocking of ads and trackers on or off for the person. The person approves a card first.", schema, |a| format!("Turn ads and trackers blocking {}", if a["on"].as_bool().unwrap_or(true) { "on" } else { "off" }), move |a| {
            let on = arg_bool(a, "on")?;
            let mut cfg = bb::load(&*c);
            cfg.enabled = on;
            bb::save(&*c, &cfg);
            bb::apply(&*c);
            e.audit("settings.browser", &format!("Block ads and trackers: {}.", if on { "on" } else { "off" }));
            Ok(format!("Blocking ads and trackers is {}.", if on { "on" } else { "off" }))
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"list": {"type": "string", "description": "easylist, easyprivacy, ublock-filters or standard (EasyList and EasyPrivacy)"}, "url": {"type": "string", "description": "Instead of list: an https:// address of a filter list"}}});
        let describe = |a: &Value| match (a["url"].as_str(), a["list"].as_str()) {
            (Some(u), _) if !u.is_empty() => format!("Download the filter list at {u}"),
            (_, Some(l)) => format!("Download the filter list {l} from its own server"),
            _ => "Download a filter list".to_string(),
        };
        v.push(Entry::change("Browser", "browser_block_download", "Download a filter list for the ads and trackers blocker: easylist, easyprivacy, ublock-filters, standard (EasyList and EasyPrivacy) or an https address. It comes from the list's own server, at most 24 MB, 12 lists; it runs in the background. The person approves a card first.", schema, describe, move |a| {
            let url = a["url"].as_str().map(str::trim).filter(|u| !u.is_empty());
            let (job, what) = match (url, a["list"].as_str().map(str::trim).filter(|l| !l.is_empty())) {
                (Some(u), _) => {
                    if !u.starts_with("https://") {
                        return Err("The address must start with https://".into());
                    }
                    (bb::Job::AddUrl(u.to_string()), format!("the list at {u}"))
                }
                (None, Some("standard")) => (bb::Job::DownloadStandard, "EasyList and EasyPrivacy".to_string()),
                (None, Some(id)) => {
                    let k = iyakki_web::blocker_lists::KNOWN.iter().find(|k| k.id == id || k.name.eq_ignore_ascii_case(id)).ok_or_else(|| "The list is easylist, easyprivacy, ublock-filters or standard, or give an https address as url".to_string())?;
                    (bb::Job::AddKnown(k.id.to_string()), k.name.to_string())
                }
                (None, None) => return Err("Say which list (easylist, easyprivacy, ublock-filters, standard) or give an https address as url".into()),
            };
            e.audit("settings.browser", &format!("Filter lists: downloading {what} (by chat)"));
            if bb::start_job(bb::lists_dir(&*c), bb::source(&*c), job) {
                Ok(format!("Downloading {what} in the background; browser_block_status shows the result."))
            } else {
                Err("A list job is already running.".into())
            }
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        v.push(Entry::change("Browser", "browser_block_update", "Download every filter list that has an address again. The person approves a card first.", no_args(), |_| "Update the filter lists".to_string(), move |_| {
            e.audit("settings.browser", "Filter lists: updating (by chat)");
            if bb::start_job(bb::lists_dir(&*c), bb::source(&*c), bb::Job::UpdateAll) {
                Ok("Updating the lists in the background; browser_block_status shows the result.".into())
            } else {
                Err("A list job is already running.".into())
            }
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        v.push(Entry::change("Browser", "browser_block_remove", "Remove every downloaded filter list (nothing is blocked afterwards until a list is downloaded again). The person approves a card first.", no_args(), |_| "Remove the filter lists".to_string(), move |_| {
            let store = bb::store(&*c);
            let n = store.list().len();
            for m in store.list() {
                store.remove(&m.id);
            }
            bb::forget_loaded();
            bb::apply(&*c);
            e.audit("settings.browser", "Removed the filter lists");
            Ok(if n == 0 { "There were no lists.".to_string() } else { format!("Removed {n} list{}.", if n == 1 { "" } else { "s" }) })
        }));
    }
    {
        let (c, e) = (cx.shared(), env.clone());
        let schema = json!({"type": "object", "properties": {"site": {"type": "string", "description": "A host name such as example.org"}, "allow": {"type": "boolean", "description": "true lets the site through the blocker, false blocks it again"}}, "required": ["site", "allow"]});
        v.push(Entry::change("Browser", "browser_block_allow", "Let one site through the ads and trackers blocker, or stop doing so. The person approves a card first.", schema, |a| format!("{} {} for ads and trackers blocking", if a["allow"].as_bool().unwrap_or(true) { "Allow" } else { "Block again" }, a["site"].as_str().unwrap_or("?")), move |a| {
            let site = arg_str(a, "site")?.trim().to_ascii_lowercase();
            if site.is_empty() || site.len() > 253 || !site.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_')) {
                return Err("That is not a host name".into());
            }
            let allow = arg_bool(a, "allow")?;
            let mut cfg = bb::load(&*c);
            if allow {
                if cfg.allow.len() >= 500 {
                    return Err("500 sites are already allowed".into());
                }
                cfg.allow.insert(site.clone());
            } else {
                cfg.allow.remove(&site);
            }
            bb::save(&*c, &cfg);
            bb::apply(&*c);
            e.audit("settings.browser", &format!("Ads and trackers: {site} {}", if allow { "allowed" } else { "blocked again" }));
            Ok(format!("{site} is {}.", if allow { "allowed through the blocker" } else { "blocked again" }))
        }));
    }
    v
}

/// What the WiFi chat tools act on (nothing real in unit tests, like the page's own environment).
pub fn wifi_ctl() -> iyakki_shared::settingstools_wifi::WifiCtl {
    #[cfg(any(test, feature = "testing"))]
    {
        return iyakki_shared::settingstools_wifi::WifiCtl::offline();
    }
    #[allow(unreachable_code)]
    iyakki_shared::settingstools_wifi::WifiCtl::real()
}

/// The carrier the agent facet takes: the same data with the settings store type-erased.
pub fn base_env(env: &Env) -> iyakki_shared::settingstools::Env {
    iyakki_shared::settingstools::Env { dir: env.dir.clone(), user: env.user.clone(), admin: env.admin, settings: Arc::new(env.settings.clone()), audit: env.audit.clone() }
}

/// Every Settings tool of this module and of the agent crate, in front of `inner`.
pub fn wrap(cx: &RunCx, inner: Arc<dyn Tools>) -> Arc<dyn Tools> {
    let user = CxChat(cx).user().to_string();
    let admin = CxChat(cx).policy().manage_settings;
    let env = Env { dir: CxChat(cx).data_dir().to_path_buf(), user: user.clone(), admin, settings: CxChat(cx).settings(), audit: CxChat(cx).audit_sink() };
    let mut entries = Vec::new();
    entries.extend(cx.b4().settings_entries_a(&base_env(&env)));
    entries.extend(super::chat_settings_assistant::entries(&CxChat(cx), &env));
    entries.extend({
        let svc = CxChat(cx).vault();
        let user = CxChat(cx).user().to_string();
        let read: iyakki_shared::settingstools_wifi::SecretReader = Arc::new(move |e: &str| svc.user_get(&user, e).map(|z| z.to_string()).map_err(|_| format!("there is no usable vault entry \"{e}\" (the vault may be locked). Ask the person to store it with vault_request, then pass its name as secret_entry.")));
        let linux = iyakki_shared::settingstools_linux::Access { allowed: CxChat(cx).policy().cli == iyakki_sec::policy::CliLevel::Full, net_hosts: CxChat(cx).policy().net_hosts.clone() };
        cx.b4().settings_entries_b(&base_env(&env), linux, iyakki_agent_api::WifiParts { ctl: wifi_ctl(), read })
    });
    entries.extend(keyboard_entries(&env, CxChat(cx).core()));
    entries.extend(pointer_entries(&env));
    entries.extend(time_entries(&env));
    entries.push(timezone_detect_entry(&env, cx.b0()));
    entries.extend(header_entries(&env, CxChat(cx).agent(), super::browser_headers::vault_values(CxChat(cx).vault(), CxChat(cx).user())));
    entries.extend(plugin_entries(&env));
    entries.extend(layout_entries(&env));
    entries.extend(display_entries(&env, crate::display::drm_dir()));
    entries.extend(block_entries(&CxChat(cx), &env));
    entries.extend(safe_browsing_entries(&CxChat(cx), &env));
    entries.extend(super::chat_browser_data::entries(&CxChat(cx), &env));
    entries.extend(super::chat_camvision::entries(&CxChat(cx), &env));
    entries.extend(super::chat_themes::entries(&CxChat(cx), &env));
    entries.extend(super::chat_monitor::entries(&CxChat(cx), &env));
    entries.extend(super::chat_devicetest::entries(&CxChat(cx), &env));
    entries.extend(super::chat_resume::entries(&CxChat(cx), &env));
    entries.extend(super::chat_runs::entries(&CxChat(cx), &env));
    entries.extend(super::chat_widgets::entries(&CxChat(cx), &env));
    entries.extend(super::chat_hostname::entries(&env, CxChat(cx).core()));
    entries.extend(super::chat_tales_add::entries(cx, &env));
    entries.extend(super::chat_app_open::entries(cx, &env));
    entries.extend(super::chat_open_site::entries(cx, &env));
    entries.extend(super::chat_annotate::entries(cx, &env));
    entries.extend(super::chat_embedbrowser::entries(&CxChat(cx), &env));
    entries.extend(super::chat_embedcameras::entries(&CxChat(cx), &env));
    entries.extend(super::chat_features::entries(&CxChat(cx), &env));
    entries.extend(super::chat_work::entries(&CxChat(cx), &env));
    entries.extend(super::chat_soundvoice::entries(&CxChat(cx), &env));
    entries.extend(super::chat_appevents::entries(&CxChat(cx), &env, inner.clone()));
    entries.extend(super::chat_embedmedia::entries(&CxChat(cx), &env));
    Arc::new(SettingsTools::new(inner, admin, entries))
}

/// The paragraphs of the system prompt about these tools.
pub fn prompt_rules(admin: bool) -> String {
    let mut s = String::new();
    s.push_str(iyakki_shared::settingstools_views::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_backup::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_notifs::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_saver::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_wasmtiles::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_startup::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_buildvol::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_gemini::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_geminivoice::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_sound::PROMPT_RULE);
    s.push_str(iyakki_shared::quotes::PROMPT_RULE);
    s.push_str(super::chat_settings_assistant::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_memory::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_linux::PROMPT_RULE);
    s.push_str(iyakki_shared::settingstools_datasci::PROMPT_RULE);
    if admin {
        s.push_str(iyakki_shared::settingstools_access::PROMPT_RULE);
    }
    s.push_str(iyakki_shared::settingstools_machine::PROMPT_RULE);
    if admin {
        s.push_str(iyakki_shared::settingstools_podtls::PROMPT_RULE);
    }
    s.push_str(iyakki_shared::settingstools_net::MEDIA_RULE);
    if admin {
        s.push_str(iyakki_shared::settingstools_net::PROMPT_RULE);
        s.push_str(iyakki_shared::settingstools_wifi::PROMPT_RULE);
    }
    s.push_str(PROMPT_RULE);
    s.push_str(super::chat_browser_data::PROMPT_RULE);
    s.push_str(super::chat_camvision::PROMPT_RULE);
    s.push_str(super::chat_themes::PROMPT_RULE);
    s.push_str(super::chat_monitor::PROMPT_RULE);
    s.push_str(super::chat_devicetest::PROMPT_RULE);
    s.push_str(super::chat_resume::PROMPT_RULE);
    s.push_str(super::chat_runs::PROMPT_RULE);
    s.push_str(super::chat_widgets::PROMPT_RULE);
    s.push_str(super::chat_hostname::PROMPT_RULE);
    s.push_str(super::chat_tales_add::PROMPT_RULE);
    s.push_str(super::chat_app_open::PROMPT_RULE);
    s.push_str(super::chat_open_site::PROMPT_RULE);
    s.push_str(super::chat_annotate::PROMPT_RULE);
    s.push_str(super::chat_embedbrowser::PROMPT_RULE);
    s.push_str(super::chat_embedcameras::PROMPT_RULE);
    s.push_str(super::chat_features::PROMPT_RULE);
    s.push_str(super::chat_work::PROMPT_RULE);
    s.push_str(super::chat_soundvoice::PROMPT_RULE);
    s.push_str(super::chat_appevents::PROMPT_RULE);
    s.push_str(super::chat_embedmedia::PROMPT_RULE);
    s
}


#[cfg(test)]
mod stock_prompt_tests {
    // Q-CHATSTOCKS-1209: the stock widget tools are explained in the chat's system prompt (they were not, so the model said it had no way to read the widget)
    #[test]
    fn the_stock_widget_tools_are_in_the_chat_prompt() {
        let prompt = super::prompt_rules(false);
        for n in ["desktop_widgets_status", "desktop_widgets_set", "stock_news", "stock_brief", "quotes_refresh"] {
            assert!(prompt.contains(n), "{n} is not explained in the system prompt");
        }
    }
}
