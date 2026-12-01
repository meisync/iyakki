//! The core-backed HOST FILES port of the WASM tile (row F-SDK-2700): the app's [`HostFilesPort`] over the tile's one door, `call("hostfiles", method, json)`. The host
//! checks the manifest's capability (`hostfiles`) before a call reaches the core; the core roots the browser at the host home, never lists hidden folders or links
//! that lead out, copies nothing over a file without asking, keeps a share read-only until writing is on, and writes the audit lines. A host that does not know the
//! domain refuses each call and the port says so in words (the app then shows its "not available here" page).
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown):
//!
//! * `availability` → `{}`; `consented` → `{"yes": true}`; `consent` → `{}`; `home` → `{"home": "/host" | null}`; `dest_label` → `{"text": "your Uploads folder"}`;
//! * `mounts` → `{"mounts": [{"name", "path", "write"}]}`; `link` `{"folder"}` → `{"mount": {..}}`; `set_write` `{"name", "on"}`; `unlink` `{"name"}`;
//! * `listing` `{"dir"}` → `{"listing": {"dir", "shown", "at_home", "parent": null | "..", "writable", "quick": [["label", "path"]], "dirs": [{"name", "path"}], "files": [..]}}`;
//! * `is_dir` `{"path"}` → `{"yes": true}`; `resolve` `{"path"}` → `{"path": ".." | null}`;
//! * `stats_start` `{"dir"}`; `stats_poll` → `{"stats": {"files", "bytes", "media", "capped"} | null}`;
//! * `remembered` `{"folder"}` → `{"choice": "link" | "copy" | null}`; `remember` `{"folder", "choice"}`;
//! * `plan` `{"paths"}` → `{"plan": {"files", "bytes", "conflicts", "refused"}}`; `copy_start` `{"paths", "on_exists": "fail" | "keep_both" | "replace", "then_unlink"}` → `{}`
//!   or `{"error"}` (told by the next poll, never silent); `copy_poll` → `{"state": "idle"}`, `{"state": "running", "done", "total"}`, `{"state": "done", "files", "unlinked"}`
//!   or `{"state": "done", "error"}`;
//! * `export` `{"dir", "name", "src"}` → `{"path"}`; `stage_bytes` `{"name", "bytes": [..]}` → `{"path"}`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::hostfiles::{Choice, CopyDone, CopyState, Entry, HostFilesPort, Listing, Mount, OnExists, PlanInfo, Stats, UNAVAILABLE_SENTENCE};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = UNAVAILABLE_SENTENCE;

pub struct CoreHostFiles<S: Source> {
    door: Shared<S>,
    /// The sentence of a copy that could not start, told by the next poll.
    refused_start: Option<String>,
}

impl<S: Source> CoreHostFiles<S> {
    pub fn new(door: Shared<S>) -> CoreHostFiles<S> {
        CoreHostFiles { door, refused_start: None }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("hostfiles", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.call(method, args).map(|_| ())
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    list(v, k).iter().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

fn mount_of(v: &Value) -> Mount {
    Mount { name: text(v, "name"), path: text(v, "path"), write: flag(v, "write") }
}

fn entry_of(v: &Value) -> Entry {
    Entry { name: text(v, "name"), path: text(v, "path") }
}

fn listing_of(v: &Value) -> Listing {
    Listing {
        dir: text(v, "dir"),
        shown: text(v, "shown"),
        at_home: flag(v, "at_home"),
        parent: v.get("parent").and_then(Value::as_str).map(str::to_string),
        writable: flag(v, "writable"),
        quick: list(v, "quick").iter().filter_map(|q| Some((q.get(0)?.as_str()?.to_string(), q.get(1)?.as_str()?.to_string()))).collect(),
        dirs: list(v, "dirs").iter().map(entry_of).collect(),
        files: list(v, "files").iter().map(entry_of).collect(),
    }
}

fn on_exists_word(o: OnExists) -> &'static str {
    match o {
        OnExists::Fail => "fail",
        OnExists::KeepBoth => "keep_both",
        OnExists::Replace => "replace",
    }
}

impl<S: Source> HostFilesPort for CoreHostFiles<S> {
    fn availability(&mut self) -> Result<(), String> {
        self.done("availability", json!({}))
    }

    fn consented(&mut self) -> bool {
        matches!(self.call("consented", json!({})), Ok(v) if flag(&v, "yes"))
    }

    fn consent(&mut self) {
        let _ = self.done("consent", json!({}));
    }

    fn home(&mut self) -> Option<String> {
        self.call("home", json!({})).ok().and_then(|v| v.get("home").and_then(Value::as_str).map(str::to_string))
    }

    fn dest_label(&mut self) -> String {
        self.call("dest_label", json!({})).map(|v| text(&v, "text")).unwrap_or_default()
    }

    fn mounts(&mut self) -> Vec<Mount> {
        self.call("mounts", json!({})).map(|v| list(&v, "mounts").iter().map(mount_of).collect()).unwrap_or_default()
    }

    fn listing(&mut self, dir: &str) -> Result<Listing, String> {
        self.call("listing", json!({ "dir": dir })).map(|v| listing_of(v.get("listing").unwrap_or(&Value::Null)))
    }

    fn is_dir(&mut self, path: &str) -> bool {
        matches!(self.call("is_dir", json!({ "path": path })), Ok(v) if flag(&v, "yes"))
    }

    fn resolve(&mut self, path: &str) -> Option<String> {
        self.call("resolve", json!({ "path": path })).ok().and_then(|v| v.get("path").and_then(Value::as_str).map(str::to_string))
    }

    fn stats_start(&mut self, dir: &str) {
        let _ = self.done("stats_start", json!({ "dir": dir }));
    }

    fn stats_poll(&mut self) -> Option<Stats> {
        let v = self.call("stats_poll", json!({})).ok()?;
        let s = v.get("stats").filter(|s| s.is_object())?;
        Some(Stats { files: num(s, "files"), bytes: num(s, "bytes"), media: num(s, "media"), capped: flag(s, "capped") })
    }

    fn remembered(&mut self, folder: &str) -> Option<Choice> {
        match self.call("remembered", json!({ "folder": folder })).ok()?.get("choice").and_then(Value::as_str) {
            Some("link") => Some(Choice::Link),
            Some("copy") => Some(Choice::Copy),
            _ => None,
        }
    }

    fn remember(&mut self, folder: &str, c: Choice) {
        let _ = self.done("remember", json!({ "folder": folder, "choice": if c == Choice::Link { "link" } else { "copy" } }));
    }

    fn link(&mut self, folder: &str) -> Result<Mount, String> {
        self.call("link", json!({ "folder": folder })).map(|v| mount_of(v.get("mount").unwrap_or(&Value::Null)))
    }

    fn set_write(&mut self, name: &str, on: bool) -> Result<(), String> {
        self.done("set_write", json!({ "name": name, "on": on }))
    }

    fn unlink(&mut self, name: &str) -> Result<(), String> {
        self.done("unlink", json!({ "name": name }))
    }

    fn plan(&mut self, paths: &[String]) -> PlanInfo {
        match self.call("plan", json!({ "paths": paths })) {
            Ok(v) => {
                let p = v.get("plan").cloned().unwrap_or(Value::Null);
                PlanInfo { files: num(&p, "files") as usize, bytes: num(&p, "bytes"), conflicts: strings(&p, "conflicts"), refused: strings(&p, "refused") }
            }
            Err(e) => PlanInfo { refused: vec![e], ..PlanInfo::default() },
        }
    }

    fn copy_start(&mut self, paths: &[String], on: OnExists, then_unlink: Option<String>) {
        if let Err(e) = self.done("copy_start", json!({ "paths": paths, "on_exists": on_exists_word(on), "then_unlink": then_unlink })) {
            // never silent: the refusal is what the next poll says
            self.refused_start = Some(e);
        }
    }

    fn copy_poll(&mut self) -> CopyState {
        if let Some(e) = self.refused_start.take() {
            return CopyState::Done(Err(e));
        }
        let Ok(v) = self.call("copy_poll", json!({})) else { return CopyState::Idle };
        match text(&v, "state").as_str() {
            "running" => CopyState::Running { done: num(&v, "done"), total: num(&v, "total") },
            "done" => match v.get("error").and_then(Value::as_str) {
                Some(e) => CopyState::Done(Err(e.to_string())),
                None => CopyState::Done(Ok(CopyDone { files: num(&v, "files") as usize, unlinked: v.get("unlinked").and_then(Value::as_str).map(str::to_string) })),
            },
            _ => CopyState::Idle,
        }
    }

    fn export(&mut self, dir: &str, name: &str, src: &str) -> Result<String, String> {
        self.call("export", json!({ "dir": dir, "name": name, "src": src })).map(|v| text(&v, "path"))
    }

    fn stage_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.call("stage_bytes", json!({ "name": name, "bytes": bytes })).map(|v| text(&v, "path"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &Value) -> Result<Value, String>) -> (CoreHostFiles<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreHostFiles::new(Shared::new(Script(log.clone(), f))), log)
    }

    fn the_core(m: &str, a: &Value) -> Result<Value, String> {
        Ok(match m {
            "consented" => json!({ "yes": true }),
            "home" => json!({ "home": "/host" }),
            "dest_label" => json!({ "text": "your Uploads folder" }),
            "mounts" => json!({ "mounts": [{ "name": "Music", "path": "/host/Music", "write": false }] }),
            "listing" if a["dir"] == "/etc" => json!({ "error": "That folder is outside the host home." }),
            "listing" => json!({ "listing": { "dir": "/host", "shown": "~", "at_home": true, "parent": null, "writable": true, "quick": [["Music", "/host/Music"]], "dirs": [{ "name": "Music", "path": "/host/Music" }], "files": [{ "name": "a.csv", "path": "/host/a.csv" }] } }),
            "is_dir" => json!({ "yes": a["path"] == "/host/Music" }),
            "resolve" if a["path"] == "/nope" => json!({ "path": null }),
            "resolve" => json!({ "path": "/host/Music" }),
            "stats_poll" => json!({ "stats": { "files": 8, "bytes": 800, "media": 8, "capped": false } }),
            "remembered" => json!({ "choice": "link" }),
            "link" if a["folder"] == "/etc" => json!({ "error": "That folder cannot be shared." }),
            "link" => json!({ "mount": { "name": "Music", "path": "/host/Music", "write": false } }),
            "plan" => json!({ "plan": { "files": 2, "bytes": 30, "conflicts": ["a.csv"], "refused": ["id_rsa: private key"] } }),
            "copy_start" if a["on_exists"] == "replace" => json!({ "error": "A copy is already going on." }),
            "copy_poll" => json!({ "state": "done", "files": 2, "unlinked": "Music" }),
            "export" => json!({ "path": format!("{}/{}", a["dir"].as_str().unwrap_or(""), a["name"].as_str().unwrap_or("")) }),
            "stage_bytes" => json!({ "path": "out/report.txt" }),
            _ => json!({}),
        })
    }

    #[test]
    fn the_computer_is_read_and_every_shape_reaches_the_app() {
        let (mut p, log) = port(the_core);
        assert!(p.availability().is_ok() && p.consented());
        assert_eq!((p.home().as_deref(), p.dest_label().as_str()), (Some("/host"), "your Uploads folder"));
        assert_eq!(p.mounts()[0], Mount { name: "Music".into(), path: "/host/Music".into(), write: false });
        let l = p.listing("").unwrap();
        assert_eq!((l.shown.as_str(), l.at_home, l.parent, l.quick[0].1.as_str(), l.dirs[0].name.as_str(), l.files[0].path.as_str()), ("~", true, None, "/host/Music", "Music", "/host/a.csv"));
        assert_eq!(p.listing("/etc").unwrap_err(), "That folder is outside the host home.");
        assert!(p.is_dir("/host/Music") && !p.is_dir("/host/a.csv"));
        assert_eq!((p.resolve("/x").as_deref(), p.resolve("/nope")), (Some("/host/Music"), None));
        assert_eq!(p.stats_poll(), Some(Stats { files: 8, bytes: 800, media: 8, capped: false }));
        assert_eq!(p.remembered("/host/Music"), Some(Choice::Link));
        let plan = p.plan(&["/host/a.csv".into()]);
        assert_eq!((plan.files, plan.bytes, plan.conflicts, plan.refused), (2, 30, vec!["a.csv".to_string()], vec!["id_rsa: private key".to_string()]));
        assert_eq!(p.copy_poll(), CopyState::Done(Ok(CopyDone { files: 2, unlinked: Some("Music".into()) })));
        assert!(log.borrow().iter().any(|l| l.contains("hostfiles.plan") && l.contains("/host/a.csv")), "{:?}", log.borrow());
    }

    #[test]
    fn changes_are_encoded_for_the_core_and_its_refusals_are_the_sentences_shown_and_a_refused_copy_is_told_by_the_next_poll() {
        let (mut p, log) = port(the_core);
        assert_eq!(p.link("/host/Music").unwrap().name, "Music");
        assert_eq!(p.link("/etc").unwrap_err(), "That folder cannot be shared.");
        assert!(p.set_write("Music", true).is_ok() && p.unlink("Music").is_ok());
        p.remember("/host/Music", Choice::Copy);
        p.stats_start("/host/Music");
        p.copy_start(&["/host/Music".into()], OnExists::KeepBoth, Some("Music".into()));
        p.copy_start(&["/host/Music".into()], OnExists::Replace, None);
        assert_eq!(p.copy_poll(), CopyState::Done(Err("A copy is already going on.".into())), "the refusal of the start is never silent");
        assert_eq!(p.copy_poll(), CopyState::Done(Ok(CopyDone { files: 2, unlinked: Some("Music".into()) })), "and told once");
        assert_eq!(p.export("/host/Documents", "r.txt", "out/r.txt").unwrap(), "/host/Documents/r.txt");
        assert_eq!(p.stage_bytes("report.txt", b"hi").unwrap(), "out/report.txt");
        let l = log.borrow();
        assert!(l.iter().any(|x| x.contains("hostfiles.copy_start") && x.contains("\"on_exists\":\"keep_both\"") && x.contains("\"then_unlink\":\"Music\"")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("hostfiles.remember") && x.contains("\"choice\":\"copy\"")));
        assert!(l.iter().any(|x| x.contains("hostfiles.set_write") && x.contains("\"on\":true")));
        assert!(l.iter().any(|x| x.contains("hostfiles.stage_bytes") && x.contains("[104,105]")));
    }

    #[test]
    fn a_closed_door_says_host_files_are_not_here_and_does_nothing() {
        let (mut p, _) = port(|_, _| Err("unknown domain".into()));
        assert_eq!(p.availability().unwrap_err(), UNAVAILABLE);
        assert!(!p.consented() && p.home().is_none() && p.mounts().is_empty() && p.dest_label().is_empty());
        assert_eq!(p.listing("").unwrap_err(), UNAVAILABLE);
        assert!(!p.is_dir("/x") && p.resolve("/x").is_none() && p.stats_poll().is_none() && p.remembered("/x").is_none());
        assert_eq!(p.link("/x").unwrap_err(), UNAVAILABLE);
        assert_eq!(p.plan(&["/x".into()]).refused, vec![UNAVAILABLE.to_string()]);
        p.copy_start(&["/x".into()], OnExists::Fail, None);
        assert_eq!(p.copy_poll(), CopyState::Done(Err(UNAVAILABLE.into())));
        assert_eq!(p.copy_poll(), CopyState::Idle);
        assert_eq!(p.export("/x", "n", "s").unwrap_err(), UNAVAILABLE);
    }
}
