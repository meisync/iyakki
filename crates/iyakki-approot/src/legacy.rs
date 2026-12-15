//! F-SDK-9401: the table of the old places each built-in app keeps its data, for [`Roots::elsewhere`] and the migration runner (F-APPFS-04). WHAT: [`legacy_places`] gives one
//! [`Legacy`] row per old place of one person: the app, the standard folder its data belongs in, the old folder or file under the data folder, and what the app needs to be
//! changed (read from the layout table in docs/development/DATA-LAYOUT-AND-UPGRADE.md, which was made from the loaders). WHY: nothing is moved without knowing where it is; the list
//! says which apps still write outside their root and what each needs, so the migration can be done app by app. Nothing here moves or reads a file: the table only names places.
//! Stricter choice (the plan was silent): a person name that is not a plain name gives an empty table, so a name can never point a place outside the data folder.
//! Audit status: made from the layout document and the loaders it names; an app that writes somewhere not in that document is not in this table (add a row when one is found).
//! HOW to remove: delete this file and its `mod`/`pub use` lines in `lib.rs`.

use super::*;

/// One row of the table, written short: (app, standard folder, place under the data folder with `{u}` for the person, what the app needs).
type Row = (&'static str, &'static str, &'static str, &'static str);

/// The places under the data folder. `home/{u}/...` is the person's own home folder (their files stay theirs; the app's own subfolder is what moves).
const PLACES: [Row; 23] = [
    ("browser", "settings", "web-profile/{u}", "the engine keeps its profile where it is told to: point it at the root's settings folder"),
    ("browser", "cache", "cache/web/{u}", "a cache that may be deleted at any time: point the engine at the root's cache folder"),
    ("browser", "settings", "browser-{u}.json", "the settings file is written by the shell: write it through the app root"),
    ("browser", "settings", "browser-data-{u}.json", "bookmarks and history: write them through the app root"),
    ("browser", "download", "home/{u}/Downloads", "downloads are the person's own: they stay in Downloads and the root gets a link by share"),
    ("devtools", "settings", "devtools-{u}.json", "the page's own state: write it through the app root"),
    ("devtools", "settings", "ssh/{u}", "connections and host keys: write them through the app root and keep the key table in the vault"),
    ("radio", "settings", "radio-{u}.json", "the station list: write it through the app root"),
    ("media", "settings", "media-{u}.json", "the player's own choices: write them through the app root"),
    ("media", "cache", "media-index-{u}.json", "an index that is rebuilt when lost: write it to the root's cache folder"),
    ("calendar", "document", "calendar", "one file per person: write it through the app root"),
    ("messages", "settings", "msg", "accounts and state, tokens are in the vault: write them through the app root"),
    ("chat", "document", "sessions", "chat sessions: write them through the app root, one folder per person"),
    ("runs", "document", "runs", "run records: write them through the app root"),
    ("knowledge", "document", "kb", "rebuilt from the documents when lost: write it to the root's cache folder"),
    ("flows", "document", "home/{u}/Flows", "the person's own flows: they stay in the home; the app reaches them by a share"),
    ("dash", "document", "home/{u}/Dashboards", "the person's own dashboards: they stay in the home; the app reaches them by a share"),
    ("tales", "document", "home/{u}/Stories", "the story library is the person's own: it stays in the home; the app reaches it by a share"),
    ("workspaces", "document", "home/{u}/Workspaces", "the person's own workspaces: they stay in the home; the IDE reaches them by a share"),
    ("store", "settings", "store/appdata", "each installed app keeps `appdata/<kind>/<scope>/<name>`: the store moves each into the app's root at update"),
    ("inbox", "settings", "inbox/{u}.json", "notifications and tasks: write them through the app root"),
    ("firewall", "settings", "firewall.json", "a machine file, not a person's: it stays with the system and is listed so nobody moves it by mistake"),
    ("settings", "settings", "settings.json", "a machine file, not a person's: it stays with the system and is listed so nobody moves it by mistake"),
];

/// A person name that is a plain name (no `/`, no `..`, not empty, no NUL).
fn plain_user(u: &str) -> bool {
    !u.is_empty() && u.len() <= MAX_ID && u != "." && u != ".." && !u.contains(['/', '\\', '\0'])
}

/// The old places of `user` under `data` (the data folder, `/var/lib/iyakki` on the image). `home` is the person's home folder, kept for the caller: a place under `home/{u}/` is
/// built from `data`. Empty for a name that is not a plain name.
pub fn legacy_places(data: &Path, _home: &Path, user: &str) -> Vec<Legacy> {
    if !plain_user(user) {
        return Vec::new();
    }
    PLACES.iter().map(|(app, folder, place, need)| Legacy { app, folder, path: data.join(place.replace("{u}", user)), need }).collect()
}
