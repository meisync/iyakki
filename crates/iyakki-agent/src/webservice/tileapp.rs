//! The `app` domain of the browser tile host (F-SDK-8300): the door by which a tile asks ANOTHER app to do one thing. The first and only ask is the CHAT tile's Edit
//! chip, `("edit", "open:PATH")`; the wire is written in `iyakki-app-chat`'s `core_port.rs` (`app.available` answers `{"apps": [..]}`, `app.ask {app, item}` answers
//! `{"ok": true, "said": ..}` or `{"ok": false, "error": ..}`).
//!
//! What this host does for the ask, the same as the shell's `edit_request.rs` does for the desk's request (the stricter reading where the two differ):
//! * the account must have the editor (the same right as the EDIT tile), else a sentence;
//! * the path must be plain names inside THE PERSON'S OWN home (`check_rel`), a file the core's files may give (no link, nothing hidden, text, preview size);
//! * an audit line `edit.open-from-chat` with the path (a name, never the text of the file), `refused` when it said no;
//! * an app other than `edit` is refused in words (nothing else may be asked through this door).
//!
//! What this host does NOT do: open the editor tile in the person's page. A tile in a browser has no shell around it; the answer says what the editor will open and
//! the page that shows the tiles follows it (`PendingOpens`, kept by the service's tile host). To remove: delete this file, its `mod` line, the name in `DOMAINS` and the arm in `real.rs`.

use super::tiledomain::{args, text, TileDomain};
use iyakki_core_api::files::check_rel;
use iyakki_core_api::Files;
use iyakki_sec::policy::{App, Policy};
#[cfg(test)]
use iyakki_sec::policy::Role;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The id of the tile the page opens for an `edit` request (the SDK editor).
pub const EDIT_TILE: &str = "edit-sdk";

/// F-SDK-8300: what the core said yes to and the editor has not taken yet, one per person (the key is the signed-in user, never a name a tile makes up). The CHAT tile's
/// `app.ask` puts it here when the answer is yes; the page is told (`follow_for`) and opens the Edit tile, which takes it (`app.take_open`) once. A new yes replaces an older one.
///
/// ONE PER SERVICE (the tile host of the service keeps it, `TileHost::opens`), never one per process: a person's name is a name of ONE service's accounts. While it was a
/// process-wide table, a yes given to "ann" of one service was followed by the page of every other service in the process that had an "ann" (another listener, another
/// tenant's service, and every test harness: the load flake of the real-Chrome test, KI-9992).
#[derive(Clone, Default)]
pub struct PendingOpens(Arc<Mutex<HashMap<String, String>>>);

impl PendingOpens {
    fn table(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn put(&self, user: &str, item: &str) {
        let mut p = self.table();
        if p.len() < 256 || p.contains_key(user) {
            p.insert(user.to_string(), item.to_string());
        }
    }

    /// The request the person's Edit tile has not taken yet, taken now (once).
    pub fn take_open(&self, user: &str) -> Option<String> {
        self.table().remove(user)
    }

    /// What the answer of a tile call tells the page when a request waits: `{"tile": "edit-sdk", "item": "open:PATH"}`, but never to the Edit tile itself (it takes the request).
    pub fn follow_for(&self, user: &str, from_tile: &str) -> Option<Value> {
        if from_tile == EDIT_TILE {
            return None;
        }
        let item = self.table().get(user).cloned()?;
        Some(json!({ "tile": EDIT_TILE, "item": item }))
    }
}

/// The largest file the editor is asked to open (the preview size of the files view).
const MAX_OPEN: usize = 256 * 1024;

/// What the host lets one person's tile ask of other apps.
pub trait AppAsk: Send + Sync {
    /// The apps that may be asked at all by this person.
    fn available(&self) -> Vec<&'static str>;
    /// Ask `app` to do `item`: the sentence that says what will happen, or the sentence of the refusal.
    fn ask(&self, app: &str, item: &str) -> Result<String, String>;
    /// The request a yes left for this person's Edit tile, taken now (given once); `None`: nothing waits.
    fn take_open(&self) -> Option<String> {
        None
    }
}

/// The real one: the person's rights and the core's files.
pub struct ServicesApp {
    files: Arc<dyn Files>,
    user: String,
    policy: Policy,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    /// The waiting requests of the service this person is signed in to.
    opens: PendingOpens,
}

impl ServicesApp {
    pub fn new(files: Arc<dyn Files>, user: &str, policy: Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, opens: PendingOpens) -> ServicesApp {
        ServicesApp { files, user: user.to_string(), policy, audit, opens }
    }

    fn check(&self, app: &str, item: &str) -> Result<String, String> {
        if app != "edit" {
            return Err("This page can only ask the editor.".into());
        }
        let Some(path) = item.strip_prefix("open:") else { return Err("That is not a file the editor can open.".into()) };
        if !self.policy.allows_app(App::Edit) {
            return Err("Your account may not use the editor.".into());
        }
        if self.user.is_empty() {
            return Err("Sign in first.".into());
        }
        check_rel(path).map_err(|e| format!("The editor cannot open that: {e}."))?;
        match self.files.read_text(&self.user, path, MAX_OPEN) {
            Ok(_) => Ok(format!("The editor will open {path}.")),
            Err(e) if e == iyakki_core_api::files::NO_FILES => Err("This computer has no file access for the chat.".into()),
            Err(e) => Err(format!("The editor cannot open that: {e}.")),
        }
    }
}

impl AppAsk for ServicesApp {
    fn available(&self) -> Vec<&'static str> {
        if self.policy.allows_app(App::Edit) {
            vec!["edit"]
        } else {
            Vec::new()
        }
    }

    fn take_open(&self) -> Option<String> {
        if self.user.is_empty() {
            return None;
        }
        self.opens.take_open(&self.user)
    }

    fn ask(&self, app: &str, item: &str) -> Result<String, String> {
        let r = self.check(app, item);
        match &r {
            Ok(_) => {
                (self.audit)("edit.open-from-chat", item.strip_prefix("open:").unwrap_or(""));
                // F-SDK-8300: the page follows this answer by opening the Edit tile, which takes the request
                self.opens.put(&self.user, item);
            }
            Err(_) => (self.audit)("edit.open-from-chat", "refused"),
        }
        r
    }
}

/// One person's `app` domain, over an [`AppAsk`].
pub struct AppDomain(Box<dyn AppAsk>);

impl AppDomain {
    pub fn new(port: Box<dyn AppAsk>) -> AppDomain {
        AppDomain(port)
    }
}

impl TileDomain for AppDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        let a = args(json)?;
        Ok(match method {
            // F-SDK-8300: the Edit tile asks for the request the person's answer left; it is given once
            "take_open" => match self.0.take_open() {
                Some(item) => json!({ "item": item }).to_string(),
                None => json!({ "item": Value::Null }).to_string(),
            },
            "available" => json!({ "apps": self.0.available() }).to_string(),
            "ask" => match self.0.ask(text(&a, "app"), text(&a, "item")) {
                Ok(said) => json!({ "ok": true, "said": said }).to_string(),
                Err(e) => json!({ "ok": false, "error": e }).to_string(),
            },
            _ => return Err("unknown method".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A files facet over one made-up file `notes/a.txt`; every other path is "not there".
    struct OneFile;
    impl Files for OneFile {
        fn read_text(&self, _user: &str, path: &str, _max: usize) -> Result<String, String> {
            if path == "notes/a.txt" {
                Ok("buy milk".into())
            } else {
                Err("there is no such file".into())
            }
        }
    }

    fn rig(policy: Policy) -> (AppDomain, Arc<Mutex<Vec<String>>>) {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let l = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a, s| l.lock().unwrap().push(format!("{a} {s}")));
        (AppDomain::new(Box::new(ServicesApp::new(Arc::new(OneFile), "ann", policy, audit, PendingOpens::default()))), lines)
    }

    fn j(d: &AppDomain, m: &str, body: serde_json::Value) -> serde_json::Value {
        serde_json::from_str(&d.call(m, &body.to_string(), &|_, _| {}).unwrap()).unwrap()
    }

    #[test]
    fn the_editor_is_named_only_for_an_account_that_has_it_and_a_file_of_the_home_is_asked_for_by_name_in_the_audit() {
        let (d, lines) = rig(Role::Admin.template());
        assert_eq!(j(&d, "available", json!({}))["apps"], json!(["edit"]));
        let v = j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}));
        assert_eq!((v["ok"].clone(), v["said"].as_str()), (json!(true), Some("The editor will open notes/a.txt.")));
        let all = lines.lock().unwrap().join("\n");
        assert!(all.contains("edit.open-from-chat notes/a.txt"), "{all}");
        assert!(!all.contains("buy milk"), "never the text: {all}");
    }

    #[test]
    fn a_wrong_app_a_climbing_path_a_missing_file_and_another_request_are_sentences_and_the_audit_says_refused() {
        let (d, lines) = rig(Role::Admin.template());
        for (app, item) in [("terminal", "open:notes/a.txt"), ("edit", "open:../etc/passwd"), ("edit", "open:notes/none.txt"), ("edit", "run:ls"), ("edit", "open:/abs")] {
            let v = j(&d, "ask", json!({"app": app, "item": item}));
            assert_eq!(v["ok"], json!(false), "{app} {item}");
            assert!(v["error"].as_str().is_some_and(|e| !e.is_empty()), "{app} {item}: {v}");
        }
        let all = lines.lock().unwrap().join("\n");
        assert!(all.contains("edit.open-from-chat refused") && !all.contains("passwd"), "{all}");
        assert!(d.call("nothing", "{}", &|_, _| {}).is_err(), "an unknown method is not understood");
    }

    #[test]
    fn an_account_without_the_editor_is_not_offered_it_and_is_told_so_if_it_asks_anyway() {
        let mut p = Role::Admin.template();
        p.apps.remove(&App::Edit);
        let (d, _) = rig(p);
        assert_eq!(j(&d, "available", json!({}))["apps"], json!([]));
        assert_eq!(j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}))["error"], json!("Your account may not use the editor."));
    }

    /// F-SDK-8300 (lane S3, test first): the answer of a yes is kept for the person's Edit tile and the page is told to follow it. The request is the person's own (by their name, never
    /// a name a tile makes up), is given to the Edit tile once, is not shown to the Edit tile itself as something to follow, and a refusal leaves nothing. To remove: this test,
    /// `PendingOpens` and the `take_open` arm.
    #[test]
    fn a_yes_is_kept_for_the_edit_tile_once_and_the_page_is_told_to_follow_it_and_a_no_leaves_nothing() {
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
        let opens = PendingOpens::default();
        let d = AppDomain::new(Box::new(ServicesApp::new(Arc::new(OneFile), "zed", Role::Admin.template(), audit, opens.clone())));
        assert!(opens.follow_for("zed", "chat-sdk").is_none(), "nothing waits yet");
        let v = j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}));
        assert_eq!(v["ok"], json!(true));
        let f = opens.follow_for("zed", "chat-sdk").expect("the page is told");
        assert_eq!((f["tile"].as_str(), f["item"].as_str()), (Some("edit-sdk"), Some("open:notes/a.txt")));
        assert!(opens.follow_for("zed", "edit-sdk").is_none(), "the Edit tile is not told to follow its own request");
        assert!(opens.follow_for("yan", "chat-sdk").is_none(), "another person has none");
        // the Edit tile takes it, once
        let taken = j(&d, "take_open", json!({}));
        assert_eq!(taken["item"], json!("open:notes/a.txt"));
        assert_eq!(j(&d, "take_open", json!({}))["item"], Value::Null, "given once");
        assert!(opens.follow_for("zed", "chat-sdk").is_none(), "taken: nothing to follow any more");
        // a no leaves nothing, and does not take away an earlier yes
        let _ = j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}));
        let no = j(&d, "ask", json!({"app": "edit", "item": "open:../etc/passwd"}));
        assert_eq!(no["ok"], json!(false));
        assert_eq!(opens.take_open("zed").as_deref(), Some("open:notes/a.txt"));
        assert!(opens.take_open("zed").is_none());
    }

    /// KI-9992: the requests are one service's. A yes on one service leaves nothing for a person of the same name on another service of the same process.
    #[test]
    fn a_yes_on_one_service_leaves_nothing_for_a_person_of_the_same_name_on_another_service() {
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
        let (here, there) = (PendingOpens::default(), PendingOpens::default());
        let d = AppDomain::new(Box::new(ServicesApp::new(Arc::new(OneFile), "ann", Role::Admin.template(), audit.clone(), here.clone())));
        let other = AppDomain::new(Box::new(ServicesApp::new(Arc::new(OneFile), "ann", Role::Admin.template(), audit, there.clone())));
        assert_eq!(j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}))["ok"], json!(true));
        assert!(there.follow_for("ann", "chat-sdk").is_none(), "the other service's page follows nothing");
        assert_eq!(j(&other, "take_open", json!({}))["item"], Value::Null, "and its Edit tile is given nothing");
        assert!(here.follow_for("ann", "chat-sdk").is_some(), "the service that said yes still has it");
    }
}
