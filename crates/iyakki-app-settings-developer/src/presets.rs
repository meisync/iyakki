//! The pairing-time presets of the Pair panel (owner sketch 2026-12-08, D-DEVMODE-UX-1): three boxes, `OS DEV`, `APP DEV` and `custom approval`, chosen
//! BEFORE the other computer pairs so it gets its scopes at once. A preset only pre-ticks the permission checkboxes the person sees on the page
//! (and later on the computer's own page). `OS DEV` ticks EVERY scope the engine knows, the dangerous ones too (owner 2026-12-08: "Os dev should have
//! input:password and everything"; it is for the person's own test machines). `APP DEV` never grants a dangerous scope: the ones the engine marks
//! dangerous, and the never-list below, stay unchecked until the person ticks them one by one. `custom approval` pre-ticks nothing beyond `install`.

use crate::ports::ScopeInfo;

/// What `APP DEV` asks for.
pub const APP_DEV: &[&str] = &["install", "debug", "files", "input", "kube"];
/// Scopes `APP DEV` and `custom approval` never grant, whatever the engine says (only `OS DEV` ticks them; otherwise the person ticks them one by one, each with its own audit line).
pub const NEVER_BY_PRESET: &[&str] = &["input:password", "shell", "power", "update", "kube:write", "work"];
/// The one scope every pairing starts with.
pub const DEFAULT: &str = "install";

/// Which of the three boxes are ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presets {
    pub os_dev: bool,
    pub app_dev: bool,
    pub custom: bool,
}

impl Default for Presets {
    /// App development is the common case and holds nothing dangerous.
    fn default() -> Presets {
        Presets { os_dev: false, app_dev: true, custom: false }
    }
}

/// The scope ids a pairing gets from these boxes, in the engine's order: `OS DEV` gives every scope the engine knows (`known`), dangerous ones
/// included; otherwise the ticked presets give their lists without any dangerous or never-list scope. Nothing ticked, or `custom approval`
/// alone, gives just `install`.
pub fn scopes_for(p: &Presets, known: &[ScopeInfo]) -> Vec<String> {
    if p.os_dev {
        return known.iter().map(|s| s.id.clone()).collect();
    }
    let wanted = |id: &str| p.app_dev && APP_DEV.contains(&id);
    let mut v: Vec<String> = known.iter().filter(|s| !s.dangerous && !NEVER_BY_PRESET.contains(&s.id.as_str()) && (s.id == DEFAULT || wanted(&s.id))).map(|s| s.id.clone()).collect();
    if !v.iter().any(|s| s == DEFAULT) {
        v.insert(0, DEFAULT.into());
    }
    v
}

/// The heading a scope sits under on the permission list: `Look` (reads), `Change` (acts) or `Danger` (use with care).
pub fn group_of(s: &ScopeInfo) -> &'static str {
    if s.dangerous || NEVER_BY_PRESET.contains(&s.id.as_str()) {
        "Danger"
    } else if s.id == "debug" || s.id.starts_with("kube") {
        "Look"
    } else {
        "Change"
    }
}
