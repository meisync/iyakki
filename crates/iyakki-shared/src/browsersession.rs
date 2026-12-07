//! The person's browser session (F-BROW-102): what is kept so the browser comes back where the person left it, and what "Clear browsing data"
//! removes. Pure data and files, no process: the engine itself keeps cookies in its own profile folder (`dist/webview/host-helper.py`).
//!
//! * The two switches live in the person's `browser-<user>.json` (written by Settings): `keep_signed_in` (cookies and site storage stay,
//!   default on) and `reopen_session` ("Reopen my browser where I left off": the open tabs come back and cookies without an expiry date are
//!   kept too, default on).
//! * The snapshot is `<data>/web-profile/<user>/session.json` (mode 0600 in a 0700 folder, so inside the encrypted home when the
//!   profile is protected): the open tabs (address and title), the tab in use and the site apps. Never page contents, form data or passwords;
//!   an address that carries a secret in its query or fragment (a magic link, an OAuth redirect) is kept WITHOUT them.

use std::path::{Path, PathBuf};

/// Words that mark a query or fragment name as secret: an address with one of them is saved without its query and fragment.
pub const SECRET_WORDS: [&str; 8] = ["token", "code", "access_token", "id_token", "password", "key", "secret", "session"];

/// At most this many tabs are kept.
pub const MAX_TABS: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub keep_signed_in: bool,
    pub reopen_session: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { keep_signed_in: true, reopen_session: true }
    }
}

fn who(user: &str) -> String {
    user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect()
}

/// The person's two switches, read from their browser settings file (defaults when it is missing or damaged).
pub fn prefs(data: &Path, user: &str) -> Prefs {
    let mut p = Prefs::default();
    if let Ok(text) = std::fs::read_to_string(data.join(format!("browser-{}.json", who(user)))) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            p.keep_signed_in = v["keep_signed_in"].as_bool().unwrap_or(p.keep_signed_in);
            p.reopen_session = v["reopen_session"].as_bool().unwrap_or(p.reopen_session);
        }
    }
    p
}

/// An address as it may be written to the snapshot: without its query and fragment when either holds a secret name.
pub fn scrub_url(url: &str) -> String {
    let (head, frag) = match url.split_once('#') {
        Some((h, f)) => (h, Some(f)),
        None => (url, None),
    };
    let (base, query) = match head.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (head, None),
    };
    let secret = |part: &str| {
        part.split(['&', ';']).any(|pair| {
            let name = pair.split_once('=').map_or(pair, |(n, _)| n).to_ascii_lowercase();
            SECRET_WORDS.iter().any(|w| name.contains(w))
        })
    };
    if query.is_some_and(secret) || frag.is_some_and(secret) {
        return base.to_string();
    }
    url.to_string()
}

/// `<data>/web-profile/<user>`
pub fn profile_dir(data: &Path, user: &str) -> PathBuf {
    data.join("web-profile").join(crate::webengine::safe_name(user))
}

pub fn snapshot_path(data: &Path, user: &str) -> PathBuf {
    profile_dir(data, user).join("session.json")
}

/// The older list of addresses of the tabs outside groups (F-BROW-88), read when no snapshot exists yet.
pub fn old_open_path(data: &Path, user: &str) -> PathBuf {
    data.join(format!("browser-open-{}.json", who(user)))
}

/// A page worth bringing back: a web address (not a blank tab, a file, a data page or an internal page).
pub fn keep_open(u: &str) -> bool {
    u.len() < 2048 && (u.starts_with("https://") || u.starts_with("http://"))
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TabEntry {
    pub url: String,
    pub title: String,
    /// The site app's id when the tab is a site app (F-BROW-100).
    pub site: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Snapshot {
    pub active: usize,
    pub tabs: Vec<TabEntry>,
}

impl Snapshot {
    /// Only web addresses, scrubbed, at most [`MAX_TABS`]; the active index follows the tabs that stay.
    pub fn cleaned(&self) -> Snapshot {
        let mut tabs = Vec::new();
        let mut active = 0;
        for (i, t) in self.tabs.iter().enumerate() {
            if !keep_open(&t.url) {
                continue;
            }
            if tabs.len() >= MAX_TABS {
                break;
            }
            if i == self.active {
                active = tabs.len();
            }
            let site = t.site.as_ref().filter(|s| s.len() < 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).cloned();
            tabs.push(TabEntry { url: scrub_url(&t.url), title: t.title.chars().filter(|c| !c.is_control()).take(200).collect(), site });
        }
        Snapshot { active, tabs }
    }

    pub fn to_json(&self) -> String {
        let c = self.cleaned();
        let tabs: Vec<serde_json::Value> = c.tabs.iter().map(|t| serde_json::json!({ "url": t.url, "title": t.title, "site": t.site })).collect();
        serde_json::json!({ "v": 2, "active": c.active, "tabs": tabs }).to_string()
    }

    /// Reads the snapshot, or the older plain list of addresses (the first is then the tab in use).
    pub fn parse(text: &str) -> Option<Snapshot> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let raw = if let Some(list) = v.as_array() {
            Snapshot { active: 0, tabs: list.iter().filter_map(|u| u.as_str()).map(|u| TabEntry { url: u.to_string(), ..Default::default() }).collect() }
        } else {
            let tabs = v["tabs"].as_array()?.iter().filter_map(|t| Some(TabEntry { url: t["url"].as_str()?.to_string(), title: t["title"].as_str().unwrap_or("").to_string(), site: t["site"].as_str().map(str::to_string) })).collect();
            Snapshot { active: v["active"].as_u64().unwrap_or(0) as usize, tabs }
        };
        Some(raw.cleaned())
    }
}

/// Write the snapshot (mode 0600 in a 0700 folder, atomically). An empty one removes the file.
pub fn save(data: &Path, user: &str, snap: &Snapshot) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let path = snapshot_path(data, user);
    if snap.cleaned().tabs.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(profile_dir(data, user))?;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(snap.to_json().as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, &path)
}

/// The kept snapshot (the older list of tabs when there is none), `None` when nothing was kept.
pub fn load(data: &Path, user: &str) -> Option<Snapshot> {
    let text = std::fs::read_to_string(snapshot_path(data, user)).or_else(|_| std::fs::read_to_string(old_open_path(data, user))).ok()?;
    Snapshot::parse(&text).filter(|s| !s.tabs.is_empty())
}

/// What the chat tool `browser_session_status` says: the two switches, the number of tabs kept and the number of cookies the engine holds
/// (a count, never a name or a value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub prefs: Prefs,
    pub tabs: usize,
    pub cookies: usize,
}

pub fn status(data: &Path, user: &str) -> Status {
    let cookies = std::fs::read_to_string(profile_dir(data, user).join("data").join("cookies.count")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    Status { prefs: prefs(data, user), tabs: load(data, user).map_or(0, |s| s.tabs.len()), cookies }
}

/// Does an engine helper use this person's profile now? (It leaves `running.<pid>` in the profile's data folder; a file whose process is gone
/// is not counted.)
pub fn engine_running(data: &Path, user: &str) -> bool {
    let Ok(rd) = std::fs::read_dir(profile_dir(data, user).join("data")) else { return false };
    rd.flatten().any(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("running.")).and_then(|p| p.parse::<u32>().ok()).is_some_and(|pid| Path::new(&format!("/proc/{pid}")).exists()))
}

/// What a clear did.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cleared {
    /// Short plain names of what was removed.
    pub removed: Vec<&'static str>,
    /// The engine is running: its cookies and site data go when it next starts (a marker in the profile says so).
    pub pending: bool,
}

/// "Clear browsing data" for the full engine's profile and the session snapshot. With the engine running (`engine_live`) the engine's own
/// files are not pulled from under it: a marker makes the engine start empty (the helper removes them before it opens its database).
pub fn clear(data: &Path, user: &str, engine_live: bool) -> std::io::Result<Cleared> {
    let mut out = Cleared::default();
    for p in [snapshot_path(data, user), old_open_path(data, user)] {
        match std::fs::remove_file(&p) {
            Ok(()) => {
                if !out.removed.contains(&"open tabs") {
                    out.removed.push("open tabs");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let prof = profile_dir(data, user);
    let dd = prof.join("data");
    if engine_live {
        if dd.is_dir() {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(dd.join(CLEAR_MARKER))?;
            out.pending = true;
        }
    } else if dd.is_dir() {
        let mut any = false;
        for e in std::fs::read_dir(&dd)? {
            let e = e?;
            let p = e.path();
            if e.file_type()?.is_dir() {
                std::fs::remove_dir_all(&p)?;
            } else {
                std::fs::remove_file(&p)?;
            }
            any = true;
        }
        if any {
            out.removed.push("cookies and site data");
        }
    }
    Ok(out)
}

/// The file in the profile's data folder that tells the helper to start empty.
pub const CLEAR_MARKER: &str = "clear-pending";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_with_a_secret_in_its_query_or_fragment_is_saved_without_them() {
        for url in [
            "https://a.example/cb?code=abc123&state=x",
            "https://a.example/magic?Token=zzz",
            "https://a.example/p#access_token=abc&type=bearer",
            "https://a.example/p?x=1&api_key=abc",
            "https://a.example/p?sessionid=1",
            "https://a.example/p?id_token=1",
            "https://a.example/p?PASSWORD=1",
            "https://a.example/p?secret",
        ] {
            let got = scrub_url(url);
            assert!(!got.contains('?') && !got.contains('#') && got.starts_with("https://a.example/"), "{url} -> {got}");
        }
        for url in ["https://a.example/search?q=cats&page=2", "https://a.example/docs#install", "https://a.example/", "https://a.example/x?lang=en"] {
            assert_eq!(scrub_url(url), url);
        }
        // a secret is a name, not a value: a search for the word "token" is not hidden
        assert_eq!(scrub_url("https://a.example/s?q=token"), "https://a.example/s?q=token");
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-bs-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn tab(url: &str, title: &str) -> TabEntry {
        TabEntry { url: url.into(), title: title.into(), site: None }
    }

    #[test]
    fn the_snapshot_keeps_tabs_titles_and_the_active_tab_in_a_private_file_and_never_a_secret() {
        let d = dir("snap");
        let snap = Snapshot { active: 2, tabs: vec![tab("https://a.example/", "A"), tab("about:blank", ""), tab("https://b.example/cb?code=SECRETCODE&x=1", "B"), tab("file:///etc/passwd", "no")] };
        save(&d, "amy", &snap).unwrap();
        let path = snapshot_path(&d, "amy");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("SECRETCODE") && !text.contains("passwd"), "{text}");
        let mode = |p: &Path| std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(p).unwrap().permissions()) & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        let back = load(&d, "amy").unwrap();
        assert_eq!(back.tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(), ["https://a.example/", "https://b.example/cb"]);
        assert_eq!(back.active, 1, "the active tab is followed through the tabs that were dropped");
        assert_eq!(back.tabs[1].title, "B");
        // an empty snapshot removes the file; more than the limit is cut
        save(&d, "amy", &Snapshot::default()).unwrap();
        assert!(!path.exists() && load(&d, "amy").is_none());
        let many = Snapshot { active: 0, tabs: (0..30).map(|i| tab(&format!("https://a.example/{i}"), "")).collect() };
        save(&d, "amy", &many).unwrap();
        assert_eq!(load(&d, "amy").unwrap().tabs.len(), MAX_TABS);
    }

    #[test]
    fn the_older_list_of_open_addresses_is_still_read_and_another_person_never_sees_the_snapshot() {
        let d = dir("old");
        std::fs::write(old_open_path(&d, "amy"), r#"["https://a.example/","ftp://x/","https://b.example/"]"#).unwrap();
        let s = load(&d, "amy").unwrap();
        assert_eq!((s.active, s.tabs.len()), (0, 2));
        save(&d, "bob", &Snapshot { active: 0, tabs: vec![tab("https://bob.example/", "Bob")] }).unwrap();
        assert_ne!(snapshot_path(&d, "amy"), snapshot_path(&d, "bob"));
        assert!(load(&d, "bob").unwrap().tabs[0].url.contains("bob"));
        assert!(!load(&d, "amy").unwrap().tabs.iter().any(|t| t.url.contains("bob")), "amy sees her own tabs only");
        // a user name cannot reach outside the profile folder
        assert!(snapshot_path(&d, "../../etc").starts_with(d.join("web-profile")));
    }

    #[test]
    fn the_switches_default_on_and_are_read_from_the_persons_browser_file() {
        let d = dir("prefs");
        assert_eq!(prefs(&d, "amy"), Prefs { keep_signed_in: true, reopen_session: true });
        std::fs::write(d.join("browser-amy.json"), r#"{"keep_signed_in":false,"reopen_session":false,"js_all":true}"#).unwrap();
        assert_eq!(prefs(&d, "amy"), Prefs { keep_signed_in: false, reopen_session: false });
        std::fs::write(d.join("browser-amy.json"), "{ damaged").unwrap();
        assert_eq!(prefs(&d, "amy"), Prefs::default());
    }

    #[test]
    fn clearing_removes_the_snapshot_and_the_profile_data_or_leaves_a_marker_while_the_engine_runs() {
        let d = dir("clear");
        let dd = profile_dir(&d, "amy").join("data");
        std::fs::create_dir_all(dd.join("localstorage")).unwrap();
        std::fs::write(dd.join("cookies.sqlite"), b"x").unwrap();
        assert!(!engine_running(&d, "amy"));
        std::fs::write(dd.join("running.4000000000"), b"").unwrap();
        assert!(!engine_running(&d, "amy"), "a file of a process that is gone does not count");
        std::fs::write(dd.join(format!("running.{}", std::process::id())), b"").unwrap();
        assert!(engine_running(&d, "amy"));
        std::fs::remove_file(dd.join(format!("running.{}", std::process::id()))).unwrap();
        std::fs::write(dd.join("cookies.count"), b"7\n").unwrap();
        save(&d, "amy", &Snapshot { active: 0, tabs: vec![tab("https://a.example/", "A")] }).unwrap();
        assert_eq!(status(&d, "amy"), Status { prefs: Prefs::default(), tabs: 1, cookies: 7 });
        let live = clear(&d, "amy", true).unwrap();
        assert!(live.pending && dd.join("cookies.sqlite").exists() && dd.join(CLEAR_MARKER).exists());
        assert!(load(&d, "amy").is_none(), "the tabs go at once");
        std::fs::remove_file(dd.join(CLEAR_MARKER)).unwrap();
        save(&d, "amy", &Snapshot { active: 0, tabs: vec![tab("https://a.example/", "A")] }).unwrap();
        let done = clear(&d, "amy", false).unwrap();
        assert!(!done.pending && done.removed.contains(&"cookies and site data") && done.removed.contains(&"open tabs"));
        assert_eq!(std::fs::read_dir(&dd).unwrap().count(), 0);
        assert_eq!(status(&d, "amy").cookies, 0);
        assert!(profile_dir(&d, "amy").is_dir(), "the folder itself stays, private");
    }
}
