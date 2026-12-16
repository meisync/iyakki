//! The assistant's tools for what the SDK Store app's Installed and Settings pages do beyond the older store tools (rows F-SDK-1560 and F-SDK-1561; the install, update, update all,
//! roll back and remove tools are in `tools.rs`, and `store_outdated` with `all` true lists everything installed). Every switch on those pages has a tool:
//!
//! * `store_settings` (free): the catalogs and whether each is on, the catalog switch, the daily check, the trusted publisher keys, the release keys and the revocation list.
//! * `store_pin` and `store_enable` (ask): hold an installed item at its version, turn it off and on.
//! * `store_source_add`, `store_source_set` (on, off or remove), `store_setting_set` (the catalog switch and the daily check) and `store_trust_key` (ask, and always ask: they decide
//!   where software comes from and who is believed); administrators only, the store refuses anyone else in words.
//!
//! The agent's own run log records each call; the screen's `store.*` audit lines are the shell port's.

use iyakki_sec::policy::{App, Policy};
use serde_json::{json, Value};

use super::catalog::{Fetch, SourceKind};
use super::install::Actor;
use super::{lifecycle, Store};
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;
use crate::services::Services;

pub const NAMES: [&str; 8] = ["store_settings", "store_pin", "store_enable", "store_source_add", "store_source_set", "store_setting_set", "store_trust_key", "store_tls_pin_set"];

pub fn is_manage_tool(name: &str) -> bool {
    NAMES.contains(&name)
}

pub fn defs() -> Vec<ToolDef> {
    let obj = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let tool = |name: &str, desc: &str, schema: Value, risk: Risk, untrusted: bool| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk, untrusted };
    vec![
        tool(
            "store_settings",
            "Read the store's settings: the catalogs the person added (id, name, address or folder, on or off), whether Discover is shown, whether the daily check for updates is on, the publisher keys the person trusts, the IYAKKI release keys and how fresh the revocation list is. Read-only. Use the catalog ids with store_source_set.",
            obj(json!({}), &[]),
            Risk::Safe,
            true,
        ),
        tool(
            "store_pin",
            "Hold an installed item at its version so updates skip it (`pinned` true, the default), or let updates take it again (`pinned` false). `id` is from store_outdated (such as skill:meeting-notes). Asks. Items with nothing to update (the system's own apps) cannot be pinned.",
            obj(json!({"id": {"type": "string"}, "pinned": {"type": "boolean"}}), &["id"]),
            Risk::Ask,
            false,
        ),
        tool(
            "store_enable",
            "Turn an installed item off without removing it (`enabled` false) or on again (`enabled` true). `id` is from store_outdated. Asks. Items that did not come from a package can only be removed.",
            obj(json!({"id": {"type": "string"}, "enabled": {"type": "boolean"}}), &["id", "enabled"]),
            Risk::Ask,
            false,
        ),
        tool(
            "store_source_add",
            "Add a catalog the store reads: `kind` is `url` (an https:// address of a catalog.json) or `folder` (an absolute path such as /mnt/usb/store), `location` its address, `name` optional. Administrators only. Always asks, even in Auto mode: a catalog decides where software comes from. Its items are still reviewed before any install.",
            obj(json!({"location": {"type": "string"}, "kind": {"type": "string", "enum": ["url", "folder"]}, "name": {"type": "string"}}), &["location", "kind"]),
            Risk::Ask,
            false,
        ),
        tool(
            "store_source_set",
            "Switch a catalog on or off, or remove it: `id` from store_settings, `action` one of on, off, remove. Administrators only. Always asks, even in Auto mode. What was installed from a removed catalog stays installed.",
            obj(json!({"id": {"type": "string"}, "action": {"type": "string", "enum": ["on", "off", "remove"]}}), &["id", "action"]),
            Risk::Ask,
            false,
        ),
        tool(
            "store_setting_set",
            "Change one store setting: `name` is `catalog_switch` (show Discover and the built-in listings) or `daily_check` (once a day look for news at the stores the person added); `on` true or false. Administrators only. Asks.",
            obj(json!({"name": {"type": "string", "enum": ["catalog_switch", "daily_check"]}, "on": {"type": "boolean"}}), &["name", "on"]),
            Risk::Ask,
            false,
        ),
        tool(
            "store_trust_key",
            "Trust a publisher's public key (`key`, 64 hexadecimal characters, from the publisher) under a name (`label`): packages signed by it then show as Trusted. Administrators only. Always asks, even in Auto mode; never invent or guess a key.",
            obj(json!({"key": {"type": "string"}, "label": {"type": "string"}}), &["key", "label"]),
            Risk::Ask,
            false,
        ),
        tool(
            "store_tls_pin_set",
            "Pin the certificate of a LAN store: `id` from store_settings, `fingerprint` (SHA-256) the owner gave. Without it, only shows the certificate. Admins; always asks.",
            obj(json!({"id": {"type": "string"}, "fingerprint": {"type": "string"}}), &["id"]),
            Risk::Ask,
            false,
        ),
    ]
}

fn offered(p: &Policy) -> bool {
    p.apps.contains(&App::Store)
}

fn s<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
}

fn flag(args: &Value, k: &str, default: bool) -> bool {
    args.get(k).and_then(Value::as_bool).unwrap_or(default)
}

fn lives(svc: &Services, p: &Policy, user: &str) -> Vec<lifecycle::Life> {
    let st = Store::for_services(svc);
    st.lifecycle(svc, p, user, &st.local_catalogs(svc), &lifecycle::Ctx::default())
}

fn daily(svc: &Services) -> bool {
    svc.settings.lock().map(|s| s.get().update_check.mode == super::updatecheck::Mode::Daily).unwrap_or(false)
}

fn settings_text(svc: &Services) -> String {
    use super::revocation::Freshness;
    let st = Store::for_services(svc);
    let cfg = st.config();
    let mut out = String::from("Catalogs:\n- builtin: Built-in catalog, always there, works offline\n");
    for c in &cfg.sources {
        out.push_str(&format!("- {}: {} ({}, {}){}\n", c.id, c.name, if c.kind == SourceKind::Folder { "folder" } else { "address" }, if c.enabled { "on" } else { "off" }, if c.pin.is_empty() { String::new() } else { ", key checked".into() }));
        if !c.tls_pin.is_empty() {
            out.push_str(&format!("  certificate pinned ({}…)\n", c.tls_pin.chars().take(16).collect::<String>().to_ascii_uppercase()));
        }
        out.push_str(&format!("  {}\n", c.location));
    }
    out.push_str(&format!("Discover is {} (the catalog switch is {}{}).\n", if cfg.catalog_visible() { "shown" } else { "hidden" }, if cfg.catalog_enabled { "on" } else { "off" }, if !cfg.catalog_enabled && !cfg.sources.is_empty() { ", but a catalog is added" } else { "" }));
    out.push_str(&format!("Daily check for updates: {}.\n", if daily(svc) { "on" } else { "off" }));
    let keys = svc.packages.trusted_keys();
    if keys.is_empty() {
        out.push_str("Trusted publisher keys: none.\n");
    }
    for (k, l) in keys {
        out.push_str(&format!("Trusted publisher key: {l} ({}…)\n", k.chars().take(16).collect::<String>()));
    }
    for r in st.roots().list() {
        out.push_str(&format!("IYAKKI release key {}\n", r.id));
    }
    let revs = st.revocations();
    out.push_str(&match revs.freshness(st.now()) {
        Freshness::Missing => "Revocation list: none loaded yet.".to_string(),
        Freshness::Fresh => format!("Revocation list: number {}, recent.", revs.serial()),
        Freshness::Old(d) => format!("Revocation list: number {}, {d} days old.", revs.serial()),
    });
    out
}

/// The one line the approval card shows.
pub fn describe(svc: &Services, p: &Policy, user: &str, name: &str, args: &Value) -> Option<String> {
    Some(match name {
        "store_settings" => "read the store's settings".to_string(),
        "store_pin" | "store_enable" => {
            let id = s(args, "id").unwrap_or("");
            let title = Store::find_life(&lives(svc, p, user), id).map(|l| l.entry.title.clone()).unwrap_or_else(|_| id.to_string());
            if name == "store_pin" {
                if flag(args, "pinned", true) { format!("PIN “{title}” at its version: updates skip it until it is unpinned") } else { format!("UNPIN “{title}”: updates take it again") }
            } else if flag(args, "enabled", true) {
                format!("TURN ON “{title}”")
            } else {
                format!("TURN OFF “{title}” (it stays installed)")
            }
        }
        "store_source_add" => format!("ADD A CATALOG{}: {} {}. Items from it are still reviewed before any install.", s(args, "name").map(|n| format!(" “{n}”")).unwrap_or_default(), s(args, "kind").unwrap_or("url"), s(args, "location").unwrap_or("")),
        "store_source_set" => {
            let id = s(args, "id").unwrap_or("");
            let cfg = Store::for_services(svc).config();
            let label = cfg.sources.iter().find(|c| c.id == id).map_or_else(|| format!("“{id}” (not found)"), |c| format!("“{}” ({})", c.name, c.location));
            match s(args, "action").unwrap_or("") {
                "remove" => format!("REMOVE the catalog {label}; what was installed from it stays"),
                "off" => format!("SWITCH OFF the catalog {label}"),
                _ => format!("SWITCH ON the catalog {label}"),
            }
        }
        "store_setting_set" => {
            let on = if flag(args, "on", true) { "ON" } else { "OFF" };
            match s(args, "name").unwrap_or("") {
                "daily_check" => format!("turn the daily check for updates {on}"),
                _ => format!("turn the catalog switch {on} (Discover and the built-in listings)"),
            }
        }
        "store_trust_key" => format!("TRUST the publisher key of “{}” ({}…): packages signed by it will show as Trusted", s(args, "label").unwrap_or(""), s(args, "key").unwrap_or("").chars().take(16).collect::<String>()),
        "store_tls_pin_set" => {
            let id = s(args, "id").unwrap_or("");
            let cfg = Store::for_services(svc).config();
            let label = cfg.sources.iter().find(|c| c.id == id).map_or_else(|| format!("“{id}” (not found)"), |c| format!("“{}” ({})", c.name, c.location));
            format!("PIN the certificate of the store {label}: SHA-256 {}. Pin it only if the store's owner gave you this fingerprint; the store is then read only from this certificate.", s(args, "fingerprint").unwrap_or("(none given: only shows it)").to_ascii_uppercase().replace(':', ""))
        }
        _ => return None,
    })
}

pub fn call(name: &str, args: &Value, svc: &Services, p: &Policy, user: &str) -> Result<String, String> {
    if !offered(p) {
        return Err("your account may not use the store".into());
    }
    let st = Store::for_services(svc);
    let a = Actor::from_policy(user, p);
    match name {
        "store_settings" => Ok(settings_text(svc)),
        "store_pin" => {
            let all = lives(svc, p, user);
            let l = Store::find_life(&all, s(args, "id").ok_or("give the id (from store_outdated)")?)?;
            if flag(args, "pinned", true) {
                if !l.can_pin() {
                    return Err(format!("{} has nothing to update, so there is nothing to pin.", l.entry.title));
                }
                st.pin(&l.entry.key, &l.entry.version)?;
                Ok(format!("{} is pinned at {}: updates skip it until it is unpinned.", l.entry.title, l.entry.version))
            } else {
                st.unpin(&l.entry.key)?;
                Ok(format!("{} can be updated again.", l.entry.title))
            }
        }
        "store_enable" => {
            let all = lives(svc, p, user);
            let l = Store::find_life(&all, s(args, "id").ok_or("give the id (from store_outdated)")?)?;
            let want_on = flag(args, "enabled", true);
            let is_off = l.entry.status == super::installed::Status::Off;
            if want_on != is_off {
                return Err(format!("{} is {} already.", l.entry.title, if want_on { "on" } else { "off" }));
            }
            let m = st.toggle_installed(svc, p, user, &l.entry)?;
            Ok(m)
        }
        "store_source_add" => {
            let kind = match s(args, "kind") {
                Some("folder") => SourceKind::Folder,
                Some("url") => SourceKind::Url,
                _ => return Err("`kind` is url or folder".into()),
            };
            let location = s(args, "location").ok_or("give the address or folder")?;
            let id = st.add_source(&a, s(args, "name").unwrap_or(""), kind, location)?;
            Ok(format!("Added the catalog {id} ({location}). Its items are reviewed before any install."))
        }
        "store_source_set" => {
            let id = s(args, "id").ok_or("give the catalog id (from store_settings)")?;
            match s(args, "action") {
                Some("remove") => {
                    st.remove_source(&a, id)?;
                    Ok(format!("Removed the catalog {id}."))
                }
                Some(w @ ("on" | "off")) => {
                    let cfg = st.config();
                    let c = cfg.sources.iter().find(|c| c.id == id).ok_or("There is no such catalog.")?;
                    if c.enabled == (w == "on") {
                        return Err(format!("{} is {w} already.", c.name));
                    }
                    let on = st.toggle_source(&a, id)?;
                    Ok(format!("{} is {}.", c.name, if on { "on" } else { "off" }))
                }
                _ => Err("`action` is on, off or remove".into()),
            }
        }
        "store_setting_set" => {
            let on = args.get("on").and_then(Value::as_bool).ok_or("give `on`: true or false")?;
            match s(args, "name") {
                Some("catalog_switch") => {
                    st.set_catalog_enabled(&a, on)?;
                    Ok(if on { "The catalog is shown: Discover and Publishers are back.".into() } else { "The catalog switch is off.".to_string() })
                }
                Some("daily_check") => {
                    if !p.manage_settings {
                        return Err("Only administrators can change the store's settings.".into());
                    }
                    let mode = if on { super::updatecheck::Mode::Daily } else { super::updatecheck::Mode::Manual };
                    svc.settings.lock().map_err(|_| "the settings are busy; try again".to_string())?.update(|s| s.update_check.mode = mode).map_err(|e| e.to_string())?;
                    Ok(if on { "Updates are looked for once a day, only at the stores you added.".into() } else { "No automatic checks. Nothing is fetched unless asked.".into() })
                }
                _ => Err("`name` is catalog_switch or daily_check".into()),
            }
        }
        "store_tls_pin_set" => {
            let id = s(args, "id").ok_or("give the catalog id (from store_settings)")?;
            let cfg = st.config();
            let src = cfg.sources.iter().find(|c| c.id == id).ok_or("There is no such catalog.")?;
            let shown = super::catalog::HttpFetch(svc.quick_upstream()).peer_cert(&src.location)?;
            let up = shown.sha256.to_ascii_uppercase();
            match s(args, "fingerprint") {
                None => Ok(format!("{} shows a certificate for {}, valid until {}, SHA-256 {up}. Nothing was changed; to pin it, give this fingerprint as `fingerprint`.", src.name, shown.subject, shown.not_after)),
                Some(f) => {
                    if super::catalog::norm_tls_pin(f)? != shown.sha256 {
                        return Err(format!("that fingerprint is not the certificate {} shows now (SHA-256 {up}). Nothing was changed.", src.name));
                    }
                    st.set_tls_pin(&a, id, &shown.sha256)?;
                    Ok(format!("The certificate of {} is pinned (SHA-256 {up}, valid until {}). The store is read only from it.", src.name, shown.not_after))
                }
            }
        }
        "store_trust_key" => {
            let key = s(args, "key").ok_or("give the key")?;
            let label = s(args, "label").ok_or("give the publisher's name")?;
            st.trust_key(svc, &a, key, label)?;
            Ok("Publisher key trusted. Packages signed by it show as Trusted.".into())
        }
        _ => Err(format!("unknown tool `{name}`")),
    }
}
