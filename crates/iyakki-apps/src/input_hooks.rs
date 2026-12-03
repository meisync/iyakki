//! F-SDK-1380 (first step, the handle injection): the four things the input device layer (`input.rs`, `touchscreen.rs` and what they use) asks of the apps' process-wide agent
//! handle, behind one small trait. WHAT: [`InputHooks`] names them (the voice shortcut check, the touch recovery generation and its two notes); [`hooks`] answers with what
//! [`install`] gave, else [`ViaAgent`], which asks `crate::agent()` at call time exactly as before (so the per-tab agent of `tab::current()` still wins). WHY: the layer
//! (about 8,000 lines) can move to a crate of its own only when it no longer names `crate::agent()`; this step changes no behaviour and makes that move a file move. The test
//! `the_input_layer_asks_the_agent_only_through_the_hooks` keeps it so. HOW to remove: put the six `crate::agent().` calls back and delete this file and its `mod` line.

use std::sync::OnceLock;

/// What the input layer needs from the agent handle.
pub trait InputHooks: Send + Sync {
    /// The voice chord named in the settings, checked: the normalised shortcut, or why not.
    fn valid_shortcut(&self, name: &str) -> Result<String, String>;
    /// The touch screen's re-open generation (a changed number means the screen was opened again).
    fn touch_reopen_generation(&self) -> u64;
    /// A touch event arrived (the recovery watch resets).
    fn note_touch_event(&self);
    /// A finger was seen (the touch probe counts it).
    fn note_finger(&self);
}

/// The default: ask the apps' agent handle at call time (what the layer did before).
pub struct ViaAgent;

impl InputHooks for ViaAgent {
    fn valid_shortcut(&self, name: &str) -> Result<String, String> {
        crate::agent().geminilive_valid_shortcut(name)
    }
    fn touch_reopen_generation(&self) -> u64 {
        crate::agent().touchrecover_reopen_generation()
    }
    fn note_touch_event(&self) {
        crate::agent().touchrecover_note_event();
    }
    fn note_finger(&self) {
        crate::agent().touchprobe_note_finger();
    }
}

static HOOKS: OnceLock<Box<dyn InputHooks>> = OnceLock::new(); // flaky-ok: set once at start-up, a one-shot cell like AGENT

/// Give the layer its own hooks (once, at start-up); false when already set.
pub fn install(h: Box<dyn InputHooks>) -> bool {
    HOOKS.set(h).is_ok()
}

/// The hooks in use.
pub fn hooks() -> &'static dyn InputHooks {
    static DEFAULT: ViaAgent = ViaAgent;
    HOOKS.get().map_or(&DEFAULT as &dyn InputHooks, |b| &**b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_input_layer_asks_the_agent_only_through_the_hooks() {
        // the files of the layer the plan names (F-SDK-1380); `input_hooks.rs` itself is the one place that names the handle
        for (name, text) in [
            ("input.rs", include_str!("input.rs")),
            ("touchscreen.rs", include_str!("touchscreen.rs")),
            ("fnkeys.rs", include_str!("fnkeys.rs")),
            ("inputprofile.rs", include_str!("inputprofile.rs")),
        ] {
            let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            assert!(!code.contains("crate::agent()"), "{name} reaches for the agent handle: go through crate::input_hooks::hooks()");
        }
    }

    #[test]
    fn the_default_hooks_are_the_agent_handle_asked_at_call_time() {
        use super::InputHooks;
        // the made-up agent of the tests answers the same through the hooks as straight
        assert_eq!(super::hooks().touch_reopen_generation(), crate::agent().touchrecover_reopen_generation());
        assert_eq!(super::hooks().valid_shortcut("Ctrl+Alt+G"), crate::agent().geminilive_valid_shortcut("Ctrl+Alt+G"));
        let _ = super::ViaAgent.note_touch_event();
        let _ = super::ViaAgent.note_finger();
    }
}
