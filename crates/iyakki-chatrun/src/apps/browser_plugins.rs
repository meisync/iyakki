//! The Browser's plug-ins, per person (F-BROW-90): the file next to their other browser settings and `apply`, which hands the plug-ins
//! that are on to the full engine's extension snapshot (`iyakki_shared::browserplugins`). The assistant's tools are in `chat_settings`.

use std::path::PathBuf;
use std::sync::Mutex;

use super::RunCx;

pub fn path_for(dir: &std::path::Path, user: &str) -> PathBuf {
    let who: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    dir.join(format!("browser-plugins-{who}.json"))
}

/// What `apply` last handed over: the file's text.
pub static LOADED: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

/// Make this person's plug-ins that are on the ones the engine gets. Cheap when the file is the same text as last time.
pub fn apply(cx: &RunCx) {
    apply_at(&path_for(cx.data_dir(), &cx.session.user));
}

pub fn apply_at(path: &std::path::Path) {
    let sig = std::fs::read_to_string(path).unwrap_or_default();
    {
        let mut l = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if l.as_ref().is_some_and(|(p, s)| p == path && *s == sig) {
            return;
        }
        *l = Some((path.to_path_buf(), sig));
    }
    iyakki_shared::browserplugins::activate(iyakki_shared::browserplugins::PluginStore::open(path).list());
}

