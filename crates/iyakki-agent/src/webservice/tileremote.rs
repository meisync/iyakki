//! The `remote` domain of the browser tile host (F-SDK-2702): what the REMOTE FILES tile (`iyakki-app-remotefiles`, the wire is written in its `core_port.rs`) asks of the
//! core, answered over the SDK's `RemoteFilesPort`. The real port is [`ServicesRemote`], over the person's manager (the core's `RemoteKit`: their sessions, pinned server
//! identities, vault for passwords and keys, file rules and transfer queue, shared with the assistant's `remote_*` tools). The tile never sees a socket, a key or the vault: a
//! password travels only in the one `save` call and is in no log or audit line; the person's own files for an upload or a download are the `home` domain's.

use super::tiledomain::{args, clean, done, lock, text, TileDomain};
use crate::services::Services;
use iyakki_agent_api::RemoteKit;
use iyakki_sec::policy::Policy;
use iyakki_tile_api::remote::{Conn, Job, JobResult, TransferInfo, TransferReq};
use iyakki_ui_sdk::files::{FilesPort, MemFiles};
use iyakki_ui_sdk::remotefiles::RemoteFilesPort;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

fn id(a: &Value, k: &str) -> u64 {
    a.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// Run one call of the tile on a port; the text is the JSON `CoreRemote` decodes.
pub fn call_on(port: &mut dyn RemoteFilesPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "connections" => json!({ "conns": port.connections() }).to_string(),
        "save" => match serde_json::from_value::<Conn>(a.get("conn").cloned().unwrap_or(Value::Null)) {
            Ok(c) => done(port.save(&c, a.get("password").and_then(Value::as_str), a.get("replacing").and_then(Value::as_str))),
            Err(_) => failed("that is not a connection".into()),
        },
        "remove" => done(port.remove(text(&a, "name"))),
        "key_names" => json!({ "names": port.key_names() }).to_string(),
        "submit" => match serde_json::from_value::<Job>(a.get("job").cloned().unwrap_or(Value::Null)) {
            Ok(j) => json!({ "ticket": port.submit(j) }).to_string(),
            Err(_) => failed("that is not a job".into()),
        },
        "take" => json!({ "result": port.take(id(&a, "ticket")) }).to_string(),
        "trust" => done(port.trust(text(&a, "name"), text(&a, "fingerprint"))),
        "forget_host" => done(port.forget_host(text(&a, "name"))),
        "close" => {
            port.close(id(&a, "session"));
            json!({}).to_string()
        }
        "start_transfer" => match serde_json::from_value::<TransferReq>(a.get("req").cloned().unwrap_or(Value::Null)) {
            Ok(r) => match port.start_transfer(&r) {
                Ok(n) => json!({ "id": n }).to_string(),
                Err(e) => failed(e),
            },
            Err(_) => failed("that is not a transfer".into()),
        },
        "transfers" => json!({ "transfers": port.transfers() }).to_string(),
        "cancel_transfer" => {
            port.cancel_transfer(id(&a, "id"));
            json!({}).to_string()
        }
        "retry_transfer" => match port.retry_transfer(id(&a, "id")) {
            Ok(n) => json!({ "id": n }).to_string(),
            Err(e) => failed(e),
        },
        "clear_finished" => {
            port.clear_finished();
            json!({}).to_string()
        }
        "download_dir" => json!({ "dir": port.download_dir() }).to_string(),
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's REMOTE FILES domain over a port.
pub struct RemoteDomain(Mutex<Box<dyn RemoteFilesPort + Send>>);

impl RemoteDomain {
    pub fn new(port: Box<dyn RemoteFilesPort + Send>) -> RemoteDomain {
        RemoteDomain(Mutex::new(port))
    }
}

impl TileDomain for RemoteDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

// ---- the real port ----

/// The remote files of the signed-in person over their manager. The person's own files are not asked here (the tile reads them through `home`).
pub struct ServicesRemote {
    kit: Arc<dyn RemoteKit>,
    files: MemFiles,
}

impl ServicesRemote {
    pub fn over(kit: Arc<dyn RemoteKit>) -> ServicesRemote {
        ServicesRemote { kit, files: MemFiles::unavailable() }
    }

    /// The person's manager: their vault for passwords and keys, their file rules for the paths on this computer (the same rules as the shell's `manager_for`).
    pub fn new(svc: &Arc<Services>, core: Arc<dyn iyakki_core_api::Core>, user: &str, policy: &Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesRemote {
        let data = svc.dir().to_path_buf();
        let home = core.file_scope().roots(policy, user, &data).home;
        let downloads = home.join("Downloads");
        let _ = std::fs::create_dir_all(&downloads);
        let (p2, u2, d2) = (policy.clone(), user.to_string(), data.clone());
        let local: Arc<dyn Fn(&str, bool) -> Result<PathBuf, String> + Send + Sync> = Arc::new(move |text: &str, write: bool| {
            let roots = core.file_scope().roots(&p2, &u2, &d2);
            let expanded = PathBuf::from(roots.expand(text));
            let path = if expanded.is_absolute() { expanded } else { roots.home.join(expanded) };
            if write {
                let name = path.file_name().ok_or("that path has no file name")?.to_owned();
                let parent = std::fs::canonicalize(path.parent().ok_or("that path has no folder")?).map_err(|_| "that folder does not exist or is not allowed".to_string())?;
                let real = parent.join(name);
                if roots.contains(&parent) && roots.write_ok(&p2, &u2, &real) { Ok(real) } else { Err("outside the folders your account may write to".to_string()) }
            } else {
                let real = std::fs::canonicalize(&path).map_err(|_| "not found, or not allowed".to_string())?;
                if roots.read_ok(&p2, &u2, &real) { Ok(real) } else { Err("outside the folders your account may read".to_string()) }
            }
        });
        let kit = iyakki_agent_api::ServicesB6::remote_kit(svc, user, &data, &downloads.to_string_lossy(), local, Arc::new(move |e, d| audit(e, d)));
        ServicesRemote::over(kit)
    }
}

impl RemoteFilesPort for ServicesRemote {
    fn connections(&mut self) -> Vec<Conn> {
        self.kit.connections()
    }
    fn save(&mut self, conn: &Conn, password: Option<&str>, replacing: Option<&str>) -> Result<(), String> {
        self.kit.save(conn, password, replacing)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.kit.remove(name)
    }
    fn key_names(&mut self) -> Vec<String> {
        self.kit.key_names()
    }
    fn submit(&mut self, job: Job) -> u64 {
        self.kit.submit(job)
    }
    fn take(&mut self, ticket: u64) -> Option<JobResult> {
        self.kit.take(ticket)
    }
    fn trust(&mut self, name: &str, fingerprint: &str) -> Result<(), String> {
        self.kit.trust(name, fingerprint)
    }
    fn forget_host(&mut self, name: &str) -> Result<(), String> {
        self.kit.forget_host(name)
    }
    fn close(&mut self, session: u64) {
        self.kit.close(session)
    }
    fn start_transfer(&mut self, req: &TransferReq) -> Result<u64, String> {
        self.kit.start_transfer(req)
    }
    fn transfers(&mut self) -> Vec<TransferInfo> {
        self.kit.transfers()
    }
    fn cancel_transfer(&mut self, id: u64) {
        self.kit.cancel_transfer(id)
    }
    fn retry_transfer(&mut self, id: u64) -> Result<u64, String> {
        self.kit.retry_transfer(id)
    }
    fn clear_finished(&mut self) {
        self.kit.clear_finished()
    }
    fn download_dir(&mut self) -> String {
        self.kit.download_dir()
    }
    fn files(&mut self) -> &mut dyn FilesPort {
        &mut self.files
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::remotefiles::{MemRemote, Proto};

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    fn conn(name: &str) -> Conn {
        Conn { name: name.into(), host: "files.example.net".into(), port: 22, user: "ada".into(), proto: Proto::Sftp, ..Conn::default() }
    }

    #[test]
    fn a_connection_is_saved_with_its_password_only_to_the_port_and_jobs_and_transfers_go_through_in_the_tile_apis_shapes() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemRemote::new();
        let save = json!({ "conn": conn("office"), "password": "s3cret-pw", "replacing": null }).to_string();
        let saved = j(call_on(&mut m, &audit, "save", &save));
        assert_eq!(saved, json!({}), "{saved}");
        let conns = j(call_on(&mut m, &audit, "connections", "{}"));
        assert_eq!(conns["conns"][0]["name"], "office");
        assert!(!conns.to_string().contains("s3cret-pw"), "the password is never given back");
        assert!(j(call_on(&mut m, &audit, "key_names", "{}"))["names"].is_array());
        let t = j(call_on(&mut m, &audit, "submit", &json!({ "job": Job::Open("office".into()) }).to_string()))["ticket"].as_u64().unwrap();
        assert!(t > 0);
        let r = j(call_on(&mut m, &audit, "take", &json!({ "ticket": t }).to_string()));
        assert!(r.get("result").is_some(), "{r}");
        assert!(j(call_on(&mut m, &audit, "submit", r#"{"job":"nonsense"}"#))["error"].is_string());
        assert!(j(call_on(&mut m, &audit, "save", r#"{"conn":5}"#))["error"].is_string());
        let tr = j(call_on(&mut m, &audit, "start_transfer", &json!({ "req": TransferReq { session: 1, download: true, remote: "/a".into(), local: "a".into(), overwrite: false } }).to_string()));
        assert!(tr.get("id").is_some() || tr.get("error").is_some(), "{tr}");
        assert!(j(call_on(&mut m, &audit, "transfers", "{}"))["transfers"].is_array());
        assert!(j(call_on(&mut m, &audit, "download_dir", "{}"))["dir"].is_string());
        assert!(call_on(&mut m, &audit, "nope", "{}").is_err());
    }

    #[test]
    fn a_machine_with_no_manager_lists_nothing_and_every_change_and_job_says_why_and_the_audit_line_is_cleaned() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut off = ServicesRemote::over(Arc::new(iyakki_agent_api::NoRemoteKit));
        assert_eq!(j(call_on(&mut off, &audit, "connections", "{}"))["conns"], json!([]));
        assert!(j(call_on(&mut off, &audit, "save", &json!({ "conn": conn("a") }).to_string()))["error"].is_string());
        let t = j(call_on(&mut off, &audit, "submit", &json!({ "job": Job::Open("a".into()) }).to_string()))["ticket"].as_u64().unwrap();
        let r = j(call_on(&mut off, &audit, "take", &json!({ "ticket": t }).to_string()));
        assert!(r["result"].get("Failed").is_some(), "a job that cannot run is answered with the sentence: {r}");
        call_on(&mut off, &audit, "audit", &json!({ "action": "remote.open\nfake", "subject": "x".repeat(500) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
    }
}
