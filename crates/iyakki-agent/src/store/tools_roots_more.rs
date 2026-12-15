//! The assistant's tools for the usage page, the gathered views, the size limit and the move of old data into the app folders (rows F-APPFS-03 and F-APPFS-04): the
//! core side of what the Files app and Settings draw, over `iyakki-approot` and nothing else.
//!
//! * `app_data_usage` (free): every app's folder, biggest first, with its limit.
//! * `app_data_view` (free): the person's own pictures, videos, audio or documents across apps, by the app's own path (never the real path).
//! * `app_data_limit` (asks): set or clear an app's size limit in megabytes (kept outside the app's folder, so the app cannot change it).
//! * `app_data_old_places` (free): the apps that still keep data in an old place, with what each needs.
//! * `app_data_migrate` (asks): move one old folder of an app into its folder after a snapshot (`move`), keep the result (`confirm`) or put everything back (`rollback`).
//!
//! WHY a module of its own: `tools_roots` stays the removal tools. HOW to remove: delete this file, its `mod` line, and the names in `tools_roots`, the test lists and the
//! tool policy.

use std::path::Path;

use iyakki_approot::{legacy_places, Quota, RootError, Roots, View};
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

use super::tools_roots::bytes_words;

pub const NAMES: [&str; 5] = ["app_data_usage", "app_data_view", "app_data_limit", "app_data_old_places", "app_data_migrate"];

/// How many files of a view one answer lists (the rest is counted).
pub const VIEW_LINES: usize = 40;

pub fn defs() -> Vec<ToolDef> {
    let tool = |name: &str, desc: &str, schema: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk, untrusted: false };
    let obj = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    vec![
        tool("app_data_usage", "Show every app's folder with what it uses and its size limit, biggest first. Read-only; it never shows file names.", obj(json!({}), &[]), Risk::Safe),
        tool(
            "app_data_view",
            "List the person's own `view` (pictures, videos, audio or documents) gathered across the apps, by each app's own path (never the real path). Read-only.",
            obj(json!({"view": {"type": "string", "enum": ["pictures", "videos", "audio", "documents"]}}), &["view"]),
            Risk::Safe,
        ),
        tool(
            "app_data_limit",
            "Set the size limit of the app `app`'s own folder to `mb` megabytes (0 removes the limit). The limit is kept outside the folder, so the app cannot change it. Always asks.",
            obj(json!({"app": {"type": "string"}, "mb": {"type": "integer", "minimum": 0}}), &["app", "mb"]),
            Risk::Ask,
        ),
        tool("app_data_old_places", "List the apps that still keep data in an old place outside their own folder, with the size and what each needs. Read-only.", obj(json!({}), &[]), Risk::Safe),
        tool(
            "app_data_migrate",
            "Move the app `app`'s old data into its own folder after a snapshot (`action` move), keep the result and drop the snapshot (confirm), or put everything back (rollback). Machine files and the person's own files are never moved. Always asks.",
            obj(json!({"app": {"type": "string"}, "action": {"type": "string", "enum": ["move", "confirm", "rollback"]}}), &["app", "action"]),
            Risk::Ask,
        ),
    ]
}

/// The data folder (`IYAKKI_DATA`, else `/var/lib/iyakki`).
pub fn data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("IYAKKI_DATA").unwrap_or_else(|_| "/var/lib/iyakki".into()))
}

/// F-SDK-9988: the usage rows the screens draw (the core's structured answer; `app_data_usage` writes the same rows as one sentence).
pub fn usage_rows_in(home: &Path) -> Vec<(String, u64, Option<u64>)> {
    Roots::new(home).report().into_iter().map(|l| (l.app, l.used, l.limit)).collect()
}

/// F-SDK-9988: the rows of one gathered view as `(app, path, size)` with the number left out after `max` (by the app's own path, never the real one).
pub fn view_rows_in(home: &Path, word: &str, max: usize) -> Result<(Vec<(String, String, u64)>, usize), String> {
    let view = match word.trim().to_ascii_lowercase().as_str() {
        "pictures" => View::Pictures,
        "videos" => View::Videos,
        "audio" => View::Audio,
        "documents" => View::Documents,
        _ => return Err("`view` is pictures, videos, audio or documents".into()),
    };
    let all = Roots::new(home).gather(view);
    let left = all.len().saturating_sub(max);
    Ok((all.into_iter().take(max).map(|g| (g.app, g.path, g.size)).collect(), left))
}

/// `app_data_usage`: one line per app folder, biggest first, with its limit when it has one.
pub fn usage_in(home: &Path) -> String {
    let lines = Roots::new(home).report();
    if lines.is_empty() {
        return "No app keeps data in a folder of its own yet.".into();
    }
    let one = |l: &iyakki_approot::Line| match l.limit {
        Some(max) => format!("{} {} of {}", l.app, bytes_words(l.used), bytes_words(max)),
        None => format!("{} {} (no limit)", l.app, bytes_words(l.used)),
    };
    format!("Apps by the space their folder uses: {}.", lines.iter().map(one).collect::<Vec<_>>().join("; "))
}

/// `app_data_view`: the files of one kind of every app, by the app's own path.
pub fn view_in(home: &Path, word: &str) -> Result<String, String> {
    let (view, name) = match word.trim().to_ascii_lowercase().as_str() {
        "pictures" => (View::Pictures, "pictures"),
        "videos" => (View::Videos, "videos"),
        "audio" => (View::Audio, "audio"),
        "documents" => (View::Documents, "documents"),
        _ => return Err("`view` is pictures, videos, audio or documents".into()),
    };
    let all = Roots::new(home).gather(view);
    if all.is_empty() {
        return Ok(format!("Nothing among the {name} of the apps yet."));
    }
    let mut out = format!("{} {name}: ", all.len());
    out.push_str(&all.iter().take(VIEW_LINES).map(|g| format!("{}: {} ({})", g.app, g.path.trim_start_matches('/'), bytes_words(g.size))).collect::<Vec<_>>().join("; "));
    if all.len() > VIEW_LINES {
        out.push_str(&format!("; and {} more", all.len() - VIEW_LINES));
    }
    Ok(out)
}

/// `app_data_limit`: the total limit of one app in megabytes; 0 removes it. The per-folder limits are left as they are.
pub fn limit_in(home: &Path, app: &str, mb: u64) -> Result<String, String> {
    let roots = Roots::new(home);
    if !iyakki_approot::id_ok(app) {
        return Err(RootError::BadId.to_string());
    }
    let folders = roots.quota(app).map(|q| q.folders).unwrap_or_default();
    let total = if mb == 0 { None } else { Some(mb.checked_mul(1 << 20).ok_or("that is too many megabytes")?) };
    roots.set_quota(app, &Quota { total, folders }).map_err(|e| match e {
        RootError::NoRoot => format!("{app} has no folder of its own: see app_data_usage."),
        e => e.to_string(),
    })?;
    Ok(if mb == 0 { format!("{app} has no limit on its folder now.") } else { format!("The folder of {app} may hold {mb} MB.") })
}

/// `app_data_old_places`: where apps still keep data outside their folder.
pub fn old_places_in(data: &Path, home: &Path, user: &str) -> String {
    let found = Roots::new(home).elsewhere(&legacy_places(data, home, user));
    // F-SDK-9940: the old folders of the home that a standard folder replaced (the recordings) are listed with the apps
    let homes = iyakki_approot::old_home_folders(home);
    if found.is_empty() && homes.is_empty() {
        return "No app keeps data in an old place.".into();
    }
    let mut parts: Vec<String> = found.iter().map(|f| format!("{} {} ({})", f.app, bytes_words(f.bytes), f.need)).collect();
    parts.extend(homes.iter().map(|(o, n, b)| format!("{} {} (the folder {o} moves into {n}: app_data_migrate with app {})", o.to_ascii_lowercase(), bytes_words(*b), o.to_ascii_lowercase())));
    format!("Data still in an old place: {}.", parts.join("; "))
}

/// `app_data_migrate`: one old folder of the app moves, or the last move is kept or undone.
pub fn migrate_in(data: &Path, home: &Path, user: &str, app: &str, action: &str) -> Result<String, String> {
    if !iyakki_approot::id_ok(app) {
        return Err(RootError::BadId.to_string());
    }
    // F-SDK-9940: `recordings` is the old `Recordings` folder of the home, moved into `Audio` with the same snapshot, confirm and rollback
    if let Some(old) = iyakki_approot::HOME_RENAMES.iter().map(|(o, _)| *o).find(|o| o.eq_ignore_ascii_case(app)) {
        return match action {
            "rollback" => iyakki_approot::rollback_home_move(home, old).map(|()| format!("Everything moved out of {old} is back where it was.")).map_err(|e| e.to_string()),
            "confirm" => iyakki_approot::confirm_home_move(home, old).map(|()| format!("The move out of {old} is kept; its snapshot is dropped.")).map_err(|e| e.to_string()),
            "move" => iyakki_approot::move_home_folder(home, old)
                .map(|m| format!("Moved {} file(s) ({}) of {old} into its new folder after a snapshot. Answer with app_data_migrate confirm to keep it, or rollback to put everything back.", m.files, bytes_words(m.bytes)))
                .map_err(|e| e.to_string()),
            _ => Err("`action` is move, confirm or rollback".into()),
        };
    }
    let roots = Roots::new(home);
    match action {
        "rollback" => roots.rollback(app).map(|()| format!("Everything moved for {app} is back where it was.")).map_err(|e| e.to_string()),
        "confirm" => roots.confirm(app).map(|()| format!("The move for {app} is kept; its snapshot is dropped.")).map_err(|e| e.to_string()),
        "move" => {
            let table: Vec<_> = legacy_places(data, home, user).into_iter().filter(|l| l.app == app).collect();
            if table.is_empty() {
                return Err(format!("{app} is not in the table of old places: see app_data_old_places."));
            }
            let Some(place) = table.iter().find(|l| !l.need.contains(" stay") && std::fs::symlink_metadata(&l.path).is_ok_and(|m| m.is_dir() || m.is_file()) && !roots.elsewhere(std::slice::from_ref(l)).is_empty()) else {
                return Err(if table.iter().all(|l| l.need.contains(" stay")) {
                    format!("The data of {app} stays where it is (a machine file or the person's own files): nothing was moved.")
                } else {
                    format!("{app} has no old folder with data to move.")
                });
            };
            let m = roots.migrate(app, &place.path, place.folder).map_err(|e| e.to_string())?;
            let plural = if m.files == 1 { "file" } else { "files" };
            Ok(format!("Moved {} {plural} ({}) of {app} into its folder `{}` after a snapshot. Answer with app_data_migrate confirm to keep it, or rollback to put everything back.", m.files, bytes_words(m.bytes), place.folder))
        }
        _ => Err("`action` is move, confirm or rollback".into()),
    }
}

/// F-SDK-9989: the apps that read and write ONLY through their own folder and so may be moved without being asked (at a sign-in, with the snapshot kept for the person).
/// Empty on purpose: an app is added here when its code no longer opens the old place (the "need" column of `legacy_places`); moving the data of an app that still reads the old
/// place would lose it for that app. To remove: delete this constant and `migrate_ready_in`.
pub const AUTO_READY: &[&str] = &[];

/// F-SDK-9989: the run by itself, for the apps in `ready`: one old place per app moves after a snapshot; the answer is the apps and what came of them.
pub fn migrate_ready_in(data: &Path, home: &Path, user: &str, ready: &[&str]) -> Vec<(&'static str, Result<iyakki_approot::Moved, String>)> {
    Roots::new(home).migrate_ready(&legacy_places(data, home, user), ready)
}

/// F-SDK-9989: the notices for the run by itself, `(title, body)` one per app that moved or could not move (the sign-in sends each once). Nothing is said for an app with nothing
/// left in an old place or with an unanswered snapshot, so a second run says nothing; a failed move is told in words and the data stays where it was.
pub fn ready_move_notices(data: &Path, home: &Path, user: &str, ready: &[&str]) -> Vec<(String, String)> {
    migrate_ready_in(data, home, user, ready)
        .into_iter()
        .map(|(app, r)| match r {
            Ok(m) => ("Old data of an app moved to its folder".to_string(), format!("{} file(s) of {app} are now in its own folder. A copy is kept until you answer: ask the assistant to keep the move (app_data_migrate {app} confirm) or to put everything back (rollback).", m.files)),
            Err(e) => ("Old data of an app could not move".to_string(), format!("The data of {app} was left where it is: {e}")),
        })
        .collect()
}

/// The words of the approval card.
pub fn describe_in(_home: &Path, name: &str, args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
    match name {
        "app_data_limit" => match args.get("mb").and_then(Value::as_u64) {
            Some(0) => format!("Remove the size limit of the folder of {}: it may then grow with no limit.", s("app")),
            Some(mb) => format!("Let the folder of {} hold at most {mb} MB; a write that would pass it is refused.", s("app")),
            None => format!("Change the size limit of the folder of {}.", s("app")),
        },
        "app_data_migrate" => match s("action") {
            "rollback" => format!("Put everything moved for {} back where it was.", s("app")),
            "confirm" => format!("Keep the move for {} and drop its snapshot; there is no way back after this.", s("app")),
            _ => format!("Move the old data of {} into its own folder. A snapshot is taken first, and rollback puts everything back.", s("app")),
        },
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-approots-more-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(h: &Path, app: &str, path: &str, n: usize) {
        Roots::new(h).ensure(app).unwrap().write(path, &vec![b'x'; n]).unwrap();
    }

    #[test]
    fn the_usage_page_lists_the_apps_biggest_first_with_their_limit_and_no_file_name() {
        let h = home("usage");
        assert!(usage_in(&h).contains("No app"), "{}", usage_in(&h));
        put(&h, "notes", "/document/secret.txt", 100);
        put(&h, "mail", "/document/a.txt", 3000);
        limit_in(&h, "mail", 64).unwrap();
        let s = usage_in(&h);
        assert!(s.find("mail").unwrap() < s.find("notes").unwrap(), "biggest first: {s}");
        assert!(s.contains("64.0 MB") && !s.contains("secret.txt"), "{s}");
    }

    #[test]
    fn a_view_gathers_one_kind_across_apps_by_the_apps_own_path_and_a_wrong_word_is_refused() {
        let h = home("view");
        put(&h, "photos", "/photo/a.jpg", 10);
        put(&h, "camera", "/photo/b.jpg", 20);
        put(&h, "notes", "/document/n.txt", 5);
        let s = view_in(&h, "pictures").unwrap();
        assert!(s.contains("photos") && s.contains("photo/a.jpg") && s.contains("camera"), "{s}");
        assert!(!s.contains("n.txt") && !s.contains(h.to_str().unwrap()), "no other kind, no real path: {s}");
        assert!(view_in(&h, "documents").unwrap().contains("n.txt"));
        assert!(view_in(&h, "videos").unwrap().contains("Nothing"));
        assert!(view_in(&h, "../etc").is_err());
        for i in 0..(VIEW_LINES + 5) {
            put(&h, "photos", &format!("/photo/many{i:03}.jpg"), 1);
        }
        assert!(view_in(&h, "pictures").unwrap().contains("more"), "a long list says how many are left out");
    }

    #[test]
    fn the_screens_get_structured_rows_that_say_what_the_tools_say() {
        let h = home("rows");
        put(&h, "notes", "/document/n.txt", 100);
        put(&h, "mail", "/document/a.txt", 3000);
        put(&h, "photos", "/photo/a.jpg", 10);
        limit_in(&h, "mail", 64).unwrap();
        let u = usage_rows_in(&h);
        assert_eq!(u.iter().map(|r| r.0.as_str()).collect::<Vec<_>>().first(), Some(&"mail"), "biggest first");
        assert_eq!(u.iter().find(|r| r.0 == "mail").map(|r| r.2), Some(Some(64 << 20)));
        let (rows, left) = view_rows_in(&h, "pictures", 10).unwrap();
        assert_eq!((rows.len(), left), (1, 0));
        assert_eq!((rows[0].0.as_str(), rows[0].1.trim_start_matches('/'), rows[0].2), ("photos", "photo/a.jpg", 10));
        assert!(!rows[0].1.contains(h.to_str().unwrap()), "never the real path");
        assert_eq!(view_rows_in(&h, "documents", 1).unwrap().1, 1, "the rest is counted");
        assert!(view_rows_in(&h, "../etc", 5).is_err());
    }

    #[test]
    fn a_limit_is_set_cleared_and_refused_for_a_bad_name_or_an_app_without_a_folder() {
        let h = home("limit");
        put(&h, "notes", "/document/a.txt", 10);
        assert!(limit_in(&h, "notes", 8).unwrap().contains("8"));
        assert_eq!(Roots::new(&h).quota("notes").unwrap().total, Some(8 << 20));
        assert!(limit_in(&h, "notes", 0).unwrap().contains("no limit"));
        assert!(Roots::new(&h).quota("notes").is_none());
        assert!(limit_in(&h, "ghost", 8).is_err());
        assert!(limit_in(&h, "../x", 8).is_err());
    }

    #[test]
    fn old_data_is_listed_then_moved_after_a_snapshot_confirmed_or_rolled_back_and_machine_files_are_never_moved() {
        let h = home("migrate-h");
        let d = home("migrate-d");
        assert!(old_places_in(&d, &h, "ann").contains("No app"), "{}", old_places_in(&d, &h, "ann"));
        std::fs::create_dir_all(d.join("calendar")).unwrap();
        std::fs::write(d.join("calendar/cal.json"), b"events").unwrap();
        std::fs::write(d.join("firewall.json"), b"machine").unwrap();
        let s = old_places_in(&d, &h, "ann");
        assert!(s.contains("calendar") && s.contains("firewall"), "{s}");
        assert!(migrate_in(&d, &h, "ann", "firewall", "move").unwrap_err().contains("stays"), "a machine file stays");
        assert!(d.join("firewall.json").exists());
        let said = migrate_in(&d, &h, "ann", "calendar", "move").unwrap();
        assert!(said.contains("1 file") && said.contains("confirm") && said.contains("rollback"), "{said}");
        assert!(!d.join("calendar/cal.json").exists());
        assert_eq!(Roots::new(&h).root_of("calendar").unwrap().read("/document/cal.json").unwrap(), b"events");
        assert!(Roots::new(&h).snapshot_exists("calendar"));
        // a second move waits for the first to be answered
        assert!(migrate_in(&d, &h, "ann", "calendar", "move").is_err());
        migrate_in(&d, &h, "ann", "calendar", "rollback").unwrap();
        assert_eq!(std::fs::read(d.join("calendar/cal.json")).unwrap(), b"events", "everything is back");
        migrate_in(&d, &h, "ann", "calendar", "move").unwrap();
        assert!(migrate_in(&d, &h, "ann", "calendar", "confirm").unwrap().contains("kept"));
        assert!(!Roots::new(&h).snapshot_exists("calendar"));
        assert!(migrate_in(&d, &h, "ann", "calendar", "dance").is_err());
        assert!(migrate_in(&d, &h, "ann", "nothing", "move").is_err());
        assert!(migrate_in(&d, &h, "../x", "calendar", "move").is_err());
    }

    #[test]
    fn a_single_old_file_moves_by_the_chat_tool_and_the_run_by_itself_moves_only_the_ready_apps() {
        let (h, d) = (home("sf-h"), home("sf-d"));
        std::fs::write(d.join("radio-ann.json"), b"stations").unwrap();
        std::fs::create_dir_all(d.join("calendar")).unwrap();
        std::fs::write(d.join("calendar/cal.json"), b"events").unwrap();
        let said = migrate_in(&d, &h, "ann", "radio", "move").unwrap();
        assert!(said.contains("1 file") && said.contains("rollback"), "{said}");
        assert_eq!(Roots::new(&h).root_of("radio").unwrap().read("/settings/radio-ann.json").unwrap(), b"stations");
        migrate_in(&d, &h, "ann", "radio", "rollback").unwrap();
        assert!(d.join("radio-ann.json").is_file());
        assert!(AUTO_READY.is_empty(), "no app is moved by itself until its code reads only its folder");
        assert!(migrate_ready_in(&d, &h, "ann", AUTO_READY).is_empty());
        assert!(d.join("calendar/cal.json").exists());
        let done = migrate_ready_in(&d, &h, "ann", &["calendar"]);
        assert_eq!(done.len(), 1);
        assert!(done[0].1.is_ok() && !d.join("calendar/cal.json").exists());
        assert!(Roots::new(&h).snapshot_exists("calendar"));
    }

    #[test]
    fn the_run_by_itself_tells_the_person_what_moved_and_what_did_not_and_never_twice_for_one_snapshot() {
        let (h, d) = (home("rn-h"), home("rn-d"));
        std::fs::create_dir_all(d.join("calendar")).unwrap();
        std::fs::write(d.join("calendar/cal.json"), b"events").unwrap();
        std::fs::write(d.join("radio-ann.json"), b"stations").unwrap();
        // no app ready: nothing moves, nothing is said
        assert!(ready_move_notices(&d, &h, "ann", &[]).is_empty());
        let n = ready_move_notices(&d, &h, "ann", &["calendar", "radio"]);
        assert_eq!(n.len(), 2, "{n:?}");
        assert!(n.iter().all(|(t, b)| !t.is_empty() && b.contains("app_data_migrate")), "{n:?}");
        assert!(n.iter().any(|(_, b)| b.contains("calendar") && b.contains("confirm") && b.contains("rollback")));
        assert!(Roots::new(&h).snapshot_exists("calendar") && Roots::new(&h).snapshot_exists("radio"));
        // the snapshot stays until answered; a second run says nothing more and moves nothing
        assert!(ready_move_notices(&d, &h, "ann", &["calendar", "radio"]).is_empty());
        // a new old file after the answer moves again and is told again
        std::fs::create_dir_all(d.join("calendar")).unwrap();
        std::fs::write(d.join("calendar/cal2.json"), b"more").unwrap();
        migrate_in(&d, &h, "ann", "calendar", "confirm").unwrap();
        let again = ready_move_notices(&d, &h, "ann", &["calendar"]);
        assert_eq!(again.len(), 1);
        assert!(again[0].1.contains("calendar"), "{again:?}");
    }

    #[test]
    fn the_old_recordings_folder_is_listed_and_moves_into_audio_by_the_same_tool_with_confirm_and_rollback() {
        let h = home("recs-h");
        let d = home("recs-d");
        std::fs::create_dir_all(h.join("Recordings")).unwrap();
        std::fs::write(h.join("Recordings/a.wav"), b"RIFF").unwrap();
        let s = old_places_in(&d, &h, "ann");
        assert!(s.contains("recordings") && s.contains("Audio"), "{s}");
        assert!(migrate_in(&d, &h, "ann", "recordings", "move").unwrap().contains("snapshot"));
        assert!(h.join("Audio/a.wav").is_file() && !h.join("Recordings").exists());
        migrate_in(&d, &h, "ann", "recordings", "rollback").unwrap();
        assert!(h.join("Recordings/a.wav").is_file() && !h.join("Audio/a.wav").exists());
        migrate_in(&d, &h, "ann", "recordings", "move").unwrap();
        assert!(migrate_in(&d, &h, "ann", "recordings", "confirm").unwrap().contains("kept"));
        assert!(migrate_in(&d, &h, "ann", "recordings", "dance").is_err());
        assert!(old_places_in(&d, &h, "ann").contains("No app"), "nothing left in the old place");
    }

    #[test]
    fn the_cards_say_what_happens_and_the_tools_ask_except_the_three_that_only_read() {
        let h = home("card");
        let l = describe_in(&h, "app_data_limit", &json!({"app": "notes", "mb": 8}));
        assert!(l.contains("notes") && l.contains("8 MB"), "{l}");
        assert!(describe_in(&h, "app_data_limit", &json!({"app": "notes", "mb": 0})).contains("no limit"));
        let m = describe_in(&h, "app_data_migrate", &json!({"app": "calendar", "action": "move"}));
        assert!(m.contains("calendar") && m.contains("snapshot"), "{m}");
        assert!(describe_in(&h, "app_data_migrate", &json!({"app": "calendar", "action": "rollback"})).contains("back"));
        let d = defs();
        assert_eq!(
            d.iter().map(|t| (t.spec.name.as_str(), t.risk == Risk::Ask)).collect::<Vec<_>>(),
            vec![("app_data_usage", false), ("app_data_view", false), ("app_data_limit", true), ("app_data_old_places", false), ("app_data_migrate", true)]
        );
    }
}
