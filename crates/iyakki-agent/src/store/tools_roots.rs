//! The assistant's tools for the folder every app keeps its own data in (rows F-SDK-9102 and F-SDK-9104, F-APPFS-01 and F-APPFS-02): `<home>/.data/<app>/`, see
//! the crate `iyakki-approot`.
//!
//! * `app_data_status` (free): the apps that have a folder of their own with its size, and the folders kept after their app was removed, each with its size per folder.
//! * `app_remove` (asks): remove an installed item (the same removal as `store_remove`) and say what happens to its data folder: kept for a later reinstall (the default) or
//!   deleted (`delete_data` true; `confirm` must be the app's name, typed by the person, and it is checked BEFORE anything is removed).
//! * `app_data_delete` (asks): delete a folder kept after a removal for good (`confirm` is the app's name, typed by the person).
//!
//! WHY a module of its own: the three tools share one meaning of a person's app folders (the roots crate), never a path built by hand, and nothing here can name a folder
//! that is not a plain app id under the person's own home. HOW to remove: delete this file, its `mod` line, the lines that name it in `tools.rs` and the three names in
//! the tool lists of the tests.

use std::path::Path;

use iyakki_approot::{RemoveData, RootError, Roots, Usage};
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const NAMES: [&str; 3] = ["app_data_status", "app_remove", "app_data_delete"];

pub fn is_roots_tool(name: &str) -> bool {
    NAMES.contains(&name) || super::tools_roots_more::NAMES.contains(&name)
}

pub fn defs() -> Vec<ToolDef> {
    let tool = |name: &str, desc: &str, schema: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk, untrusted: false };
    let obj = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let mut all = vec![
        tool(
            "app_data_status",
            "Say which apps keep data in a folder of their own (with its size) and which folders were kept after their app was removed (with the size per folder). Read-only; it never shows file names or contents.",
            obj(json!({}), &[]),
            Risk::Safe,
        ),
        tool(
            "app_remove",
            "Remove an installed item by `id` (from store_outdated), exactly like store_remove, and say what happens to the folder it kept its own data in: KEPT for a later reinstall by default, or DELETED when `delete_data` is true. Deleting needs `confirm`, which must be the app's name typed by the person (ask with ask_user; never fill it in). Always asks.",
            obj(json!({"id": {"type": "string"}, "delete_data": {"type": "boolean"}, "confirm": {"type": "string"}}), &["id"]),
            Risk::Ask,
        ),
        tool(
            "app_data_delete",
            "Delete for good the folder kept after the app `app` was removed (see app_data_status). `confirm` must be the app's name, typed by the person (ask with ask_user; never fill it in). Always asks. There is no way back.",
            obj(json!({"app": {"type": "string"}, "confirm": {"type": "string"}}), &["app", "confirm"]),
            Risk::Ask,
        ),
    ];
    all.extend(super::tools_roots_more::defs());
    all
}

/// A size in words (`2.0 KB`), the same look as the store's.
pub(super) fn bytes_words(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    if f >= K * K * K {
        format!("{:.1} GB", f / (K * K * K))
    } else if f >= K * K {
        format!("{:.1} MB", f / (K * K))
    } else if f >= K {
        format!("{:.1} KB", f / K)
    } else {
        format!("{n} B")
    }
}

/// `name 2.0 KB (document 2.0 KB)`: the size in total and the folders that hold something. Never a file name.
fn usage_words(u: &Usage) -> String {
    let parts: Vec<String> = u.folders.iter().filter(|f| f.1 > 0).map(|f| format!("{} {}", f.0, bytes_words(f.1))).collect();
    if parts.is_empty() {
        bytes_words(u.total())
    } else {
        format!("{} ({})", bytes_words(u.total()), parts.join(", "))
    }
}

fn sentence_of(e: RootError) -> String {
    e.to_string()
}

/// `app_data_status` for the home `home`.
pub fn status_in(home: &Path) -> String {
    let roots = Roots::new(home);
    let (live, kept) = (roots.live_roots(), roots.retained());
    if live.is_empty() && kept.is_empty() {
        return "No app keeps data in a folder of its own yet.".into();
    }
    let mut out = String::new();
    if live.is_empty() {
        out.push_str("No app keeps data in a folder of its own now.");
    } else {
        out.push_str("Apps with a folder of their own: ");
        out.push_str(&live.iter().map(|l| format!("{} {}", l.app, usage_words(&l.usage))).collect::<Vec<_>>().join("; "));
        out.push('.');
    }
    if !kept.is_empty() {
        out.push_str(" Kept after removal (delete one with app_data_delete): ");
        out.push_str(&kept.iter().map(|l| format!("{} {}", l.app, usage_words(&l.usage))).collect::<Vec<_>>().join("; "));
        out.push('.');
    }
    out
}

/// What `app_data_delete` does in `home`: the folder kept after a removal goes for good, once the app's name was typed.
pub fn delete_kept_in(home: &Path, app: &str, confirm: &str) -> Result<String, String> {
    match Roots::new(home).delete_retained(app, confirm) {
        Ok(()) => Ok(format!("The folder kept for {app} is deleted for good.")),
        Err(RootError::NoRoot) => Err(format!("Nothing is kept for {app}: see app_data_status.")),
        Err(RootError::NotConfirmed) => Err(format!("Deleting needs the name {app} typed by the person (ask with ask_user); nothing was deleted.")),
        Err(e) => Err(sentence_of(e)),
    }
}

/// The check that must pass BEFORE the item is removed: deleting data needs the app's name typed, and the name is a plain app name.
pub fn check_remove(app: &str, delete_data: bool, confirm: &str) -> Result<(), String> {
    if !iyakki_approot::id_ok(app) {
        return Err(sentence_of(RootError::BadId));
    }
    if delete_data && confirm != app {
        return Err(format!("Deleting the data of {app} needs its name typed by the person (ask with ask_user); nothing was removed."));
    }
    Ok(())
}

/// What happens to the app's folder once its item is removed: kept by default, deleted after the typed name. An app with no folder is not an error of the removal.
pub fn dispose_in(home: &Path, app: &str, delete_data: bool, confirm: &str) -> Result<String, String> {
    check_remove(app, delete_data, confirm)?;
    let roots = Roots::new(home);
    let how = if delete_data { RemoveData::Delete { typed: confirm.to_string() } } else { RemoveData::Keep };
    match roots.remove(app, &how) {
        Ok(()) if delete_data => Ok(format!("The folder of {app} is deleted.")),
        Ok(()) => Ok(format!("The folder of {app} is kept; installing {app} again brings it back, and app_data_delete deletes it for good.")),
        Err(RootError::NoRoot) => Ok(format!("{app} had no folder of its own.")),
        Err(e) => Err(sentence_of(e)),
    }
}

/// The app name of a store id (`tile:notes` is `notes`; an id with no kind is the name).
pub fn app_of_id(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

/// Run one of the three tools for `user` (their own home only: the actor is the signed-in person, never a name from the arguments).
pub fn call(name: &str, args: &Value, svc: &crate::services::Services, p: &iyakki_sec::policy::Policy, user: &str) -> Result<String, String> {
    call_in(&crate::scope::user_home(user), name, args, svc, p, user)
}

/// [`call`] with the person's home given (a test passes a temporary one; the removal of the item itself is the real one).
pub fn call_in(home: &Path, name: &str, args: &Value, svc: &crate::services::Services, p: &iyakki_sec::policy::Policy, user: &str) -> Result<String, String> {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
    match name {
        "app_data_status" => Ok(status_in(home)),
        "app_data_usage" => Ok(super::tools_roots_more::usage_in(home)),
        "app_data_view" => super::tools_roots_more::view_in(home, s("view")),
        "app_data_limit" => super::tools_roots_more::limit_in(home, s("app"), args.get("mb").and_then(Value::as_u64).ok_or("give `mb`, a whole number of megabytes (0 removes the limit)")?),
        "app_data_old_places" => Ok(super::tools_roots_more::old_places_in(&super::tools_roots_more::data_dir(), home, user)),
        "app_data_migrate" => super::tools_roots_more::migrate_in(&super::tools_roots_more::data_dir(), home, user, s("app"), s("action")),
        "app_data_delete" => delete_kept_in(home, s("app"), s("confirm")),
        "app_remove" => {
            let id = s("id");
            if id.is_empty() {
                return Err("give the id (from store_outdated)".into());
            }
            let (app, delete) = (app_of_id(id), args.get("delete_data").and_then(Value::as_bool).unwrap_or(false));
            // the typed name is checked BEFORE the item goes: a wrong word removes nothing
            check_remove(app, delete, s("confirm"))?;
            // the item is removed exactly as store_remove does it (its own data kept, as there); then the folder of the app is kept or deleted
            let said = super::tools::call("store_remove", &json!({"id": id}), svc, p, user)?;
            let tail = dispose_in(home, app, delete, s("confirm"))?;
            Ok(format!("{said} {tail}"))
        }
        _ => Err(format!("unknown tool `{name}`")),
    }
}

/// The words of the approval card: exactly what goes and what stays.
pub fn describe_in(home: &Path, name: &str, args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
    let roots = Roots::new(home);
    match name {
        "app_remove" => {
            let app = app_of_id(s("id"));
            let size = roots.usage(app).map(|u| format!(" ({})", usage_words(&u))).unwrap_or_default();
            if args.get("delete_data").and_then(Value::as_bool).unwrap_or(false) {
                format!("REMOVE {app} and DELETE the data in its own folder{size}. This cannot be undone; the name {app} must have been typed by you.")
            } else {
                format!("Remove {app}. Its own folder{size} is KEPT, and installing {app} again brings it back.")
            }
        }
        "app_data_delete" => {
            let app = s("app");
            let size = roots.retained().into_iter().find(|r| r.app == app).map(|r| format!(" ({})", usage_words(&r.usage))).unwrap_or_default();
            format!("Delete for good the folder kept for {app}{size}. There is no way back; the name {app} must have been typed by you.")
        }
        _ => super::tools_roots_more::describe_in(home, name, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-approots-tools-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// An app with a folder holding `n` bytes in its documents.
    fn app_with(h: &Path, app: &str, n: usize) {
        Roots::new(h).ensure(app).unwrap().write("/document/a.txt", &vec![b'x'; n]).unwrap();
    }

    #[test]
    fn the_status_names_the_apps_with_a_folder_and_the_kept_ones_with_sizes_and_never_a_file_name() {
        let h = home("status");
        assert!(status_in(&h).contains("No app keeps data"), "{}", status_in(&h));
        app_with(&h, "notes", 2048);
        app_with(&h, "mail", 10);
        Roots::new(&h).remove("mail", &RemoveData::Keep).unwrap();
        let s = status_in(&h);
        assert!(s.contains("notes") && s.contains("2.0 KB"), "{s}");
        assert!(s.contains("Kept after removal") && s.contains("mail"), "{s}");
        assert!(!s.contains("a.txt"), "no file name is shown: {s}");
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn deleting_needs_the_name_typed_and_checks_it_before_anything_goes() {
        assert!(check_remove("notes", false, "").is_ok(), "keeping the data needs nothing typed");
        assert!(check_remove("notes", true, "").unwrap_err().contains("typed"));
        assert!(check_remove("notes", true, "mail").unwrap_err().contains("typed"));
        assert!(check_remove("notes", true, "notes").is_ok());
        assert!(check_remove("../x", false, "").is_err(), "an app name is a plain name");
    }

    #[test]
    fn removing_keeps_the_folder_by_default_deletes_it_only_when_typed_and_a_kept_one_is_deleted_for_good_on_the_typed_name() {
        let h = home("dispose");
        app_with(&h, "notes", 100);
        let said = dispose_in(&h, "notes", false, "").unwrap();
        assert!(said.contains("kept"), "{said}");
        assert!(Roots::new(&h).root_of("notes").is_err() && Roots::new(&h).retained().len() == 1);
        assert!(delete_kept_in(&h, "notes", "wrong").unwrap_err().contains("type"));
        assert_eq!(Roots::new(&h).retained().len(), 1, "a wrong word deletes nothing");
        assert!(delete_kept_in(&h, "notes", "notes").unwrap().contains("deleted"));
        assert!(Roots::new(&h).retained().is_empty());
        assert!(delete_kept_in(&h, "notes", "notes").unwrap_err().contains("Nothing is kept"));
        // a live folder deleted on removal
        app_with(&h, "mail", 5);
        assert!(dispose_in(&h, "mail", true, "no").is_err());
        assert!(Roots::new(&h).root_of("mail").is_ok(), "a wrong word deletes nothing");
        assert!(dispose_in(&h, "mail", true, "mail").unwrap().contains("deleted"));
        assert!(Roots::new(&h).root_of("mail").is_err() && Roots::new(&h).retained().is_empty());
        // an app that never had a folder is not an error of the removal
        assert!(dispose_in(&h, "ghost", false, "").unwrap().contains("no folder"));
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn the_cards_say_what_goes_and_the_tools_ask_except_the_status() {
        let h = home("card");
        app_with(&h, "notes", 4096);
        let keep = describe_in(&h, "app_remove", &json!({"id": "tile:notes"}));
        assert!(keep.contains("notes") && keep.contains("KEPT"), "{keep}");
        let del = describe_in(&h, "app_remove", &json!({"id": "tile:notes", "delete_data": true}));
        assert!(del.contains("DELETE") && del.contains("4.0 KB"), "{del}");
        let kept = describe_in(&h, "app_data_delete", &json!({"app": "notes"}));
        assert!(kept.contains("for good") && kept.contains("notes"), "{kept}");
        let d = defs();
        assert_eq!(d.iter().map(|t| (t.spec.name.as_str(), t.risk == Risk::Ask)).collect::<Vec<_>>(), vec![("app_data_status", false), ("app_remove", true), ("app_data_delete", true), ("app_data_usage", false), ("app_data_view", false), ("app_data_limit", true), ("app_data_old_places", false), ("app_data_migrate", true)]);
        let _ = std::fs::remove_dir_all(&h);
    }
}
