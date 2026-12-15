//! Settings -> Vault: the ONE place in Settings that says whether a vault is locked. Nobody is signed in without typing the password
//! (there is no automatic sign-in), so a vault is locked only when it could not be opened with that password; this page says so in
//! plain words, names the passwords that wait for it (`iyakki_agent::vaultpending`: where to read them, never a value) and how to open it.
//! Other pages and messages that need a vault only point here ("Settings → Vault").

use std::path::Path;

/// The status sentence of a vault (the text after "Status: ") and whether it is the good case.
pub(super) fn status_words(system: bool, exists: bool, unlocked: bool) -> (String, bool) {
    match (system, exists, unlocked) {
        (true, false, _) => ("not created yet (created when an admin first signs in)".into(), false),
        (true, true, true) => ("unlocked".into(), true),
        (true, true, false) => ("LOCKED: sign in as an admin with access".into(), false),
        (false, _, true) => ("unlocked with your sign-in password".into(), true),
        (false, _, false) => ("LOCKED: sign in with your password, or press u to unlock it here (or R to start a fresh one)".into(), false),
    }
}

/// What waits for this person's locked vault, one line each ("Wi-Fi password"); none while the vault is open. Never a value.
pub(super) fn waiting_items(data: &Path, user: &str, unlocked: bool) -> Vec<String> {
    if unlocked {
        return Vec::new();
    }
    crate::agent().helpers_b4().vault_pending_list(data).into_iter().filter(|p| p.0 == user).map(|p| format!("{} password", p.1)).collect()
}

/// One sentence naming what waits for this person's locked vault, or none: it is shown only while the vault is locked.
pub(super) fn waiting_line(data: &Path, user: &str, unlocked: bool) -> Option<String> {
    let what = waiting_items(data, user, unlocked);
    if what.is_empty() {
        return None;
    }
    Some(format!("Waiting for this vault: {}. They are kept safe in the cluster and move in on their own once you unlock it.", what.join(", ")))
}
