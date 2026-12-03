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
//! the page that shows the tiles follows it (not written, Manual needed). To remove: delete this file, its `mod` line, the name in `DOMAINS` and the arm in `real.rs`.

use super::tiledomain::{args, text, TileDomain};
use iyakki_core_api::files::check_rel;
use iyakki_core_api::Files;
use iyakki_sec::policy::{App, Policy};
#[cfg(test)]
use iyakki_sec::policy::Role;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The id of the tile the page opens for an `edit` request (the SDK editor).
pub const EDIT_TILE: &str = "edit-sdk";

/// F-SDK-8300: what the core said yes to and the editor has not taken yet, one per person (the key is the signed-in user, never a name a tile makes up). The CHAT tile's
/// `app.ask` puts it here when the answer is yes; the page is told (`follow_for`) and opens the Edit tile, which takes it (`app.take_open`) once. A new yes replaces an older one.
fn pending() -> &'static Mutex<HashMap<String, String>> {
    static P: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

fn put_pending(user: &str, item: &str) {
    let mut p = pending().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if p.len() < 256 || p.contains_key(user) {
        p.insert(user.to_string(), item.to_string());
    }
}

/// The request the person's Edit tile has not taken yet, taken now (once).
pub fn take_open(user: &str) -> Option<String> {
    pending().lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(user)
}

/// What the answer of a tile call tells the page when a request waits: `{"tile": "edit-sdk", "item": "open:PATH"}`, but never to the Edit tile itself (it takes the request).
pub fn follow_for(user: &str, from_tile: &str) -> Option<Value> {
    if from_tile == EDIT_TILE {
        return None;
    }
    let item = pending().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(user).cloned()?;
    Some(json!({ "tile": EDIT_TILE, "item": item }))
}

/// The largest file the editor is asked to open (the preview size of the files view).
const MAX_OPEN: usize = 256 * 1024;

/// What the host lets one person's tile ask of other apps.
pub trait AppAsk: Send + Sync {
    /// The apps that may be asked at all by this person.
    fn available(&self) -> Vec<&'static str>;
    /// Ask `app` to do `item`: the sentence that says what will happen, or the sentence of the refusal.
    fn ask(&self, app: &str, item: &str) -> Result<String, String>;
    /// The person this door belongs to (their request, if any, waits under this name).
    fn user(&self) -> Option<String> {
        None
    }
}

/// The real one: the person's rights and the core's files.
pub struct ServicesApp {
    files: Arc<dyn Files>,
    user: String,
    policy: Policy,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ServicesApp {
    pub fn new(files: Arc<dyn Files>, user: &str, policy: Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesApp {
        ServicesApp { files, user: user.to_string(), policy, audit }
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

    fn user(&self) -> Option<String> {
        Some(self.user.clone()).filter(|u| !u.is_empty())
    }

    fn ask(&self, app: &str, item: &str) -> Result<String, String> {
        let r = self.check(app, item);
        match &r {
            Ok(_) => {
                (self.audit)("edit.open-from-chat", item.strip_prefix("open:").unwrap_or(""));
                // F-SDK-8300: the page follows this answer by opening the Edit tile, which takes the request
                put_pending(&self.user, item);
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
            "take_open" => match self.0.user().and_then(|u| take_open(&u)) {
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
        (AppDomain::new(Box::new(ServicesApp::new(Arc::new(OneFile), "ann", policy, audit))), lines)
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
    /// `pending`, `take_open`, `follow_for` and the `take_open` arm.
    #[test]
    fn a_yes_is_kept_for_the_edit_tile_once_and_the_page_is_told_to_follow_it_and_a_no_leaves_nothing() {
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
        let d = AppDomain::new(Box::new(ServicesApp::new(Arc::new(OneFile), "zed8300", Role::Admin.template(), audit)));
        assert!(follow_for("zed8300", "chat-sdk").is_none(), "nothing waits yet");
        let v = j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}));
        assert_eq!(v["ok"], json!(true));
        let f = follow_for("zed8300", "chat-sdk").expect("the page is told");
        assert_eq!((f["tile"].as_str(), f["item"].as_str()), (Some("edit-sdk"), Some("open:notes/a.txt")));
        assert!(follow_for("zed8300", "edit-sdk").is_none(), "the Edit tile is not told to follow its own request");
        assert!(follow_for("yan8300", "chat-sdk").is_none(), "another person has none");
        // the Edit tile takes it, once
        let taken = j(&d, "take_open", json!({}));
        assert_eq!(taken["item"], json!("open:notes/a.txt"));
        assert_eq!(j(&d, "take_open", json!({}))["item"], Value::Null, "given once");
        assert!(follow_for("zed8300", "chat-sdk").is_none(), "taken: nothing to follow any more");
        // a no leaves nothing, and does not take away an earlier yes
        let _ = j(&d, "ask", json!({"app": "edit", "item": "open:notes/a.txt"}));
        let no = j(&d, "ask", json!({"app": "edit", "item": "open:../etc/passwd"}));
        assert_eq!(no["ok"], json!(false));
        assert_eq!(take_open("zed8300").as_deref(), Some("open:notes/a.txt"));
        assert!(take_open("zed8300").is_none());
    }
}
