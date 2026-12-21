//! The assistant tools and skills the built-in apps declare (F-ASSIST-58), registered once at start-up in the core's registry (`iyakki_toolreg::global`).
//! Every consumer reads the registry: the Claude Code bridge, the built-in loop's groups, skill selection. To add an app: give it a `declaration()` (an SDK app
//! writes `UiApp::declaration`), add one line to [`declarations`].

use iyakki_toolreg::{global, AppDecl, Source};

/// The declarations of the built-in apps: Tales (its own tools and skill, plus its core chat tool `tales_story_add`) and the app opener.
pub fn declarations() -> Vec<AppDecl> {
    let mut tales = iyakki_ui_sdk::talestools::declaration();
    tales.tools.extend(super::chat_tales_add::declared_tools());
    vec![tales, super::chat_app_open::declaration(), super::chat_open_site::declaration()]
}

/// Register them (start-up of the core; running it again replaces the same entries). Returns the reasons for any declaration the registry refused (none in a good build).
pub fn register() -> Vec<String> {
    let mut why = Vec::new();
    let mut g = global().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    for d in declarations() {
        if let Err(e) = g.register(d, Source::Builtin) {
            why.extend(e);
        }
    }
    why
}
