//! "Clear browsing data" (F-BROW-102): the one function Settings -> Browser and the chat tool `browser_clear_data` both call, so a change by
//! chat and a change on the page cannot differ. It removes the session snapshot (open tabs), the full engine's cookies and site data (now,
//! or when the engine next starts while it runs), the cookies and site storage the built-in reader keeps in the vault, and the history.
//! Saved sign-in passwords, bookmarks and settings are not browsing data and stay. Nothing here reads a cookie's name or value.

use iyakki_shared::browsersession as bs;

use super::browser_data as bd;
use super::chat_port::UserData;

/// Vault names the built-in reader keeps its web storage under (`browser_persist.rs`).
pub const VAULT_PREFIX: &str = "wsd.";

pub fn clear_all(cx: &dyn UserData) -> Result<String, String> {
    let (data, user) = (cx.data_root().to_path_buf(), cx.acting_user().to_string());
    let live = bs::engine_running(&data, &user);
    let done = bs::clear(&data, &user, live).map_err(|e| format!("Some browsing data could not be removed: {e}"))?;
    let mut parts: Vec<String> = done.removed.iter().map(|s| s.to_string()).collect();
    let vault = cx.vault_handle();
    if vault.user_vault_unlocked(&user) {
        let mut n = 0;
        for name in vault.user_names(&user).unwrap_or_default().into_iter().filter(|n| n.starts_with(VAULT_PREFIX)) {
            if vault.user_delete(&user, &name).is_ok() {
                n += 1;
            }
        }
        if n > 0 {
            parts.push("cookies and site storage of the built-in browser".into());
        }
    }
    let mut d = bd::load(cx);
    if !d.history.is_empty() {
        d.clear_history();
        bd::save(cx, &d);
        parts.push("history".into());
    }
    let mut text = if parts.is_empty() { "Cleared. There was nothing to remove.".to_string() } else { format!("Cleared: {}.", parts.join(", ")) };
    if done.pending {
        text.push_str(" The full browser is open: its cookies and site data go as soon as it is closed and opened again. Sign out, or close its pages, to finish.");
    }
    Ok(text)
}
