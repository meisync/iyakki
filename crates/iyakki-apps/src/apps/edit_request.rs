//! The request the SDK Chat makes of the shell, `("edit", "open:PATH")` (F-SDK-7417): open a file of the person's own in the editor.
//!
//! The Chat app only names the path (it never reads the file, and it has already refused an empty path, a control character, `..` and more than 300 characters).
//! The shell answers it here through the core's files rules for the signed-in person, before any editor opens:
//! * the account must have the editor (the same right as the EDIT tile);
//! * the path must be plain names inside THE PERSON'S OWN home (`check_rel`; another person's folder is not reachable by any path);
//! * the file must be one the core's files may give: not a link, nothing hidden, text, at most the preview size.
//!
//! A refusal is one sentence for the person (a toast) and an audit line; nothing opens. An answer is an audit line `edit.open-from-chat` with the path (a name
//! inside the person's home, never text of the file). The editor then opens the path as the person (its own files port applies the same rules again).

use iyakki_core_api::files::check_rel;
use iyakki_sec::policy::App;

use super::AppCx;

/// The prefix of the item the Chat app sends.
pub const OPEN: &str = "open:";

/// May the Chat offer Edit to this person at all (the account has the editor)?
pub fn offered(cx: &AppCx) -> bool {
    cx.session.policy.allows_app(App::Edit)
}

/// The sentence for a request that may not be answered, `None` when the editor may open the file. Writes the audit line either way.
pub fn refusal(cx: &AppCx, item: &str) -> Option<String> {
    let user = cx.session.user.clone();
    let why = check(cx, &user, item);
    match &why {
        Some(_) => cx.audit.record(&user, "edit.open-from-chat", "refused"),
        None => cx.audit.record(&user, "edit.open-from-chat", item.strip_prefix(OPEN).unwrap_or("")),
    }
    why
}

fn check(cx: &AppCx, user: &str, item: &str) -> Option<String> {
    let Some(path) = item.strip_prefix(OPEN) else { return Some("That is not a file the editor can open.".into()) };
    if !offered(cx) {
        return Some("Your account may not use the editor.".into());
    }
    if user.is_empty() {
        return Some("Sign in first.".into());
    }
    if let Err(e) = check_rel(path) {
        return Some(format!("The editor cannot open that: {e}."));
    }
    match cx.core.files().read_text(user, path, iyakki_ui_sdk::files::MAX_PREVIEW) {
        Ok(_) => None,
        Err(e) if e == iyakki_core_api::files::NO_FILES => Some("This computer has no file access for the chat.".into()),
        Err(e) => Some(format!("The editor cannot open that: {e}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn rig(tag: &str) -> (AppCx, Arc<iyakki_core_fake::FakeCore>) {
        let mut cx = crate::apps::tests::cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        (cx, core)
    }

    #[test]
    fn a_file_of_the_persons_own_home_may_be_opened_and_the_audit_line_names_the_path_only() {
        let (cx, core) = rig("edit-request-ok");
        core.file_tree_fake().put_file("root", "notes/a.txt", "buy milk");
        assert!(offered(&cx));
        assert_eq!(refusal(&cx, "open:notes/a.txt"), None);
        let lines = cx.audit.recent(10);
        assert!(lines.iter().any(|l| l.contains("edit.open-from-chat") && l.contains("notes/a.txt")), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("buy milk")), "never the text: {lines:?}");
    }

    #[test]
    fn a_path_outside_the_home_a_link_a_folder_a_missing_file_or_another_request_is_a_sentence_and_nothing_opens() {
        let (cx, core) = rig("edit-request-no");
        core.file_tree_fake().put_file("root", "notes/a.txt", "x");
        for item in ["open:../other/secret.txt", "open:/etc/passwd", "open:notes/../../x", "open:", "open:notes", "open:nothing/here.txt", "browse:notes/a.txt", ""] {
            let why = refusal(&cx, item).unwrap_or_else(|| panic!("{item:?} must be refused"));
            assert!(!why.is_empty() && why.ends_with('.'), "{item:?}: {why}");
        }
        let lines = cx.audit.recent(20);
        assert_eq!(lines.iter().filter(|l| l.contains("edit.open-from-chat")).count(), 8, "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("secret.txt") || l.contains("passwd")), "a refused path is never written: {lines:?}");
    }

    #[test]
    fn an_account_without_the_editor_is_told_so_first() {
        let (mut cx, core) = rig("edit-request-policy");
        core.file_tree_fake().put_file("root", "a.txt", "x");
        cx.session.policy.apps.remove(&App::Edit);
        assert!(!offered(&cx));
        assert_eq!(refusal(&cx, "open:a.txt").as_deref(), Some("Your account may not use the editor."));
    }
}
