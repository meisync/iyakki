//! The core-backed REMOTE FILES port of the WASM tile (row F-SDK-2702): the app's [`RemoteFilesPort`] over the tile's one door, `call("remote", method, json)`, and the
//! person's own files (for choosing what an upload sends and where a download lands) over the door's `home` domain. The host checks the manifest's capabilities
//! (`remote`, `home`) before a call reaches the core; the core owns the person's sessions, the pinned server identities, the vault (a password goes only there, and is in
//! no log or audit line), the file rules and the transfer queue. A host that does not know the domain refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown). The connection, job, job result, transfer request and transfer are the
//! tile API's own serde shapes (`iyakki_tile_api::remote`):
//!
//! * `connections` → `{"conns": [Conn]}`; `save` `{"conn": Conn, "password": null | "..", "replacing": null | ".."}`; `remove` `{"name"}`; `key_names` → `{"names": [..]}`;
//! * `submit` `{"job": Job}` → `{"ticket": 7}`; `take` `{"ticket"}` → `{"result": JobResult | null}`; `trust` `{"name", "fingerprint"}`; `forget_host` `{"name"}`; `close` `{"session"}`;
//! * `start_transfer` `{"req": TransferReq}` → `{"id": 3}`; `transfers` → `{"transfers": [TransferInfo]}`; `cancel_transfer` `{"id"}`; `retry_transfer` `{"id"}` → `{"id": 4}`;
//!   `clear_finished`; `download_dir` → `{"dir": ".."}`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::{CoreFiles, Shared};
use iyakki_ui_sdk::files::FilesPort;
use iyakki_ui_sdk::remotefiles::{Conn, Job, JobResult, RemoteFilesPort, TransferInfo, TransferReq, UNAVAILABLE_SENTENCE};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = UNAVAILABLE_SENTENCE;

pub struct CoreRemote<S: Source> {
    door: Shared<S>,
    files: CoreFiles<S>,
}

impl<S: Source> CoreRemote<S> {
    pub fn new(door: Shared<S>) -> CoreRemote<S> {
        CoreRemote { files: CoreFiles::new(door.clone()), door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("remote", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.call(method, args).map(|_| ())
    }
}

fn many<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Vec<T> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| serde_json::from_value(x.clone()).ok()).collect()).unwrap_or_default()
}

fn id_of(v: &Value, k: &str) -> Result<u64, String> {
    v.get(k).and_then(Value::as_u64).ok_or_else(|| "The core sent an answer this window cannot read.".to_string())
}

impl<S: Source> RemoteFilesPort for CoreRemote<S> {
    fn connections(&mut self) -> Vec<Conn> {
        self.call("connections", json!({})).map(|v| many(&v, "conns")).unwrap_or_default()
    }

    fn save(&mut self, conn: &Conn, password: Option<&str>, replacing: Option<&str>) -> Result<(), String> {
        self.done("save", json!({ "conn": conn, "password": password, "replacing": replacing }))
    }

    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.done("remove", json!({ "name": name }))
    }

    fn key_names(&mut self) -> Vec<String> {
        self.call("key_names", json!({})).map(|v| many(&v, "names")).unwrap_or_default()
    }

    fn submit(&mut self, job: Job) -> u64 {
        // a ticket the core did not give is 0: the result of that ticket is the sentence of the refusal
        self.call("submit", json!({ "job": job })).and_then(|v| id_of(&v, "ticket")).unwrap_or(0)
    }

    fn take(&mut self, ticket: u64) -> Option<JobResult> {
        if ticket == 0 {
            return Some(JobResult::Failed(UNAVAILABLE.to_string()));
        }
        match self.call("take", json!({ "ticket": ticket })) {
            Ok(v) => v.get("result").filter(|r| !r.is_null()).and_then(|r| serde_json::from_value(r.clone()).ok()),
            Err(e) => Some(JobResult::Failed(e)),
        }
    }

    fn trust(&mut self, name: &str, fingerprint: &str) -> Result<(), String> {
        self.done("trust", json!({ "name": name, "fingerprint": fingerprint }))
    }

    fn forget_host(&mut self, name: &str) -> Result<(), String> {
        self.done("forget_host", json!({ "name": name }))
    }

    fn close(&mut self, session: u64) {
        let _ = self.done("close", json!({ "session": session }));
    }

    fn start_transfer(&mut self, req: &TransferReq) -> Result<u64, String> {
        self.call("start_transfer", json!({ "req": req })).and_then(|v| id_of(&v, "id"))
    }

    fn transfers(&mut self) -> Vec<TransferInfo> {
        self.call("transfers", json!({})).map(|v| many(&v, "transfers")).unwrap_or_default()
    }

    fn cancel_transfer(&mut self, id: u64) {
        let _ = self.done("cancel_transfer", json!({ "id": id }));
    }

    fn retry_transfer(&mut self, id: u64) -> Result<u64, String> {
        self.call("retry_transfer", json!({ "id": id })).and_then(|v| id_of(&v, "id"))
    }

    fn clear_finished(&mut self) {
        let _ = self.done("clear_finished", json!({}));
    }

    fn download_dir(&mut self) -> String {
        self.call("download_dir", json!({})).map(|v| v.get("dir").and_then(Value::as_str).unwrap_or_default().to_string()).unwrap_or_default()
    }

    fn files(&mut self) -> &mut dyn FilesPort {
        &mut self.files
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::remotefiles::{entry, Proto};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(domain, method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &str, &Value) -> Result<Value, String>) -> (CoreRemote<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreRemote::new(Shared::new(Script(log.clone(), f))), log)
    }

    fn conn(name: &str) -> Conn {
        Conn { name: name.into(), host: "files.example.net".into(), port: 22, user: "ada".into(), proto: Proto::Sftp, ..Conn::default() }
    }

    fn the_core(d: &str, m: &str, a: &Value) -> Result<Value, String> {
        Ok(match (d, m) {
            ("home", "list") => json!({ "entries": [{ "name": "notes.txt", "is_dir": false, "size": 12 }] }),
            (_, "connections") => json!({ "conns": [serde_json::to_value(conn("office")).unwrap()] }),
            (_, "key_names") => json!({ "names": ["laptop-key"] }),
            (_, "save") if a["conn"]["name"] == "bad" => json!({ "error": "That name is taken." }),
            (_, "submit") => json!({ "ticket": 7 }),
            (_, "take") if a["ticket"] == 7 => json!({ "result": serde_json::to_value(JobResult::Listing("/".into(), vec![entry("docs", true, 0, 5)])).unwrap() }),
            (_, "take") => json!({ "result": null }),
            (_, "start_transfer") => json!({ "id": 3 }),
            (_, "retry_transfer") => json!({ "error": "That transfer is not failed." }),
            (_, "transfers") => json!({ "transfers": [] }),
            (_, "download_dir") => json!({ "dir": "Downloads" }),
            _ => json!({}),
        })
    }

    #[test]
    fn the_saved_connections_and_the_jobs_arrive_as_the_tile_apis_own_shapes() {
        let (mut p, log) = port(the_core);
        assert_eq!(p.connections()[0].host, "files.example.net");
        assert_eq!(p.key_names(), vec!["laptop-key".to_string()]);
        let t = p.submit(Job::Open("office".into()));
        assert_eq!(t, 7);
        assert!(matches!(p.take(7), Some(JobResult::Listing(ref d, ref es)) if d == "/" && es[0].name == "docs" && es[0].is_dir), "the answer of a job is read as the core wrote it");
        assert!(p.take(8).is_none(), "an answer that is not there yet is none");
        assert_eq!(p.start_transfer(&TransferReq { session: 1, download: true, remote: "/a".into(), local: "a".into(), overwrite: false }).unwrap(), 3);
        assert_eq!(p.download_dir(), "Downloads");
        // the person's own files go through the home domain, not the remote one
        let listing = p.files().list("").unwrap();
        assert_eq!(listing.entries[0].name, "notes.txt");
        let l = log.borrow();
        assert!(l.iter().any(|x| x.starts_with("home.list")), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("remote.submit") && x.contains("office")), "{l:?}");
    }

    #[test]
    fn changes_are_encoded_for_the_core_and_its_refusals_are_the_sentences_shown_and_the_password_travels_only_in_the_save() {
        let (mut p, log) = port(the_core);
        assert!(p.save(&conn("office"), Some("s3cret-pw"), None).is_ok());
        assert_eq!(p.save(&conn("bad"), None, None).unwrap_err(), "That name is taken.");
        assert!(p.remove("office").is_ok() && p.trust("office", "SHA256:abc").is_ok() && p.forget_host("office").is_ok());
        p.close(5);
        p.cancel_transfer(3);
        p.clear_finished();
        assert_eq!(p.retry_transfer(3).unwrap_err(), "That transfer is not failed.");
        let l = log.borrow();
        let with_pw: Vec<&String> = l.iter().filter(|x| x.contains("s3cret-pw")).collect();
        assert_eq!(with_pw.len(), 1, "the password is in the one save call and nowhere else: {l:?}");
        assert!(with_pw[0].starts_with("remote.save"));
        assert!(l.iter().any(|x| x.starts_with("remote.trust") && x.contains("SHA256:abc")));
        assert!(l.iter().any(|x| x.starts_with("remote.close") && x.contains("\"session\":5")));
    }

    #[test]
    fn a_closed_door_lists_nothing_and_every_change_and_every_job_says_why() {
        let (mut p, _) = port(|_, _, _| Err("unknown domain".into()));
        assert!(p.connections().is_empty() && p.key_names().is_empty() && p.transfers().is_empty());
        assert_eq!(p.save(&conn("a"), None, None).unwrap_err(), UNAVAILABLE);
        assert_eq!(p.start_transfer(&TransferReq { session: 1, download: false, remote: "/a".into(), local: "a".into(), overwrite: false }).unwrap_err(), UNAVAILABLE);
        let t = p.submit(Job::Open("x".into()));
        assert!(matches!(p.take(t), Some(JobResult::Failed(ref e)) if e == UNAVAILABLE), "a job that was refused is answered with the sentence");
        assert_eq!(p.download_dir(), "");
    }
}
