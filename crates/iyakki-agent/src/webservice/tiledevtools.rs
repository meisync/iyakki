//! The `devtools` domain of the browser tile host (F-SDK-2364): what the DEV TOOLS tile (`iyakki-app-devtools`, the wire is written in its `core_port.rs`) asks of the core, answered
//! over the SDK's `DevToolsPort`. The thirteen tools run inside the sandbox; the domain gives the tile the four things that need the machine: a text file under the person's own file
//! rules (`@/path`, the size checked first, never the account's secrets: the core's `port_files` refuses what the account may not read), the time stamp of a saved picture, ping and the
//! port checker (the checks of [`iyakki_shared::devnet`], started by one call and read by another so no call waits), and the audit line. A picture is saved through the `home` domain, which
//! asks the person in their page; this domain never writes a file. The real port is [`ServicesDevTools`]; a made-up one (`MemDevTools`) stands in for it in a test.

use super::tiledomain::{args, clean, done, lock, num, text, TileDomain};
use iyakki_core_api::Core;
use iyakki_ui_sdk::devtools::{DevToolsPort, NetState};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// The most bytes of a file the tile may read in one call (the tile's own limit is smaller; this is the host's).
const READ_MAX: u64 = 2 * 1024 * 1024;

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

/// Run one call of the tile on a port; the text is the JSON `CoreDevTools` decodes.
pub fn call_on(port: &mut dyn DevToolsPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "read_text" => match port.read_text_file(text(&a, "path"), num(&a, "max").clamp(1, READ_MAX)) {
            Ok(t) => json!({ "text": t }).to_string(),
            Err(e) => failed(e),
        },
        "stamp" => json!({ "text": port.stamp() }).to_string(),
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        "net_ping" => done(port.net_ping(text(&a, "host"), (num(&a, "count") as usize).clamp(1, 20))),
        "net_ports" => done(port.net_ports(text(&a, "host"), text(&a, "spec"))),
        "net_poll" => match port.net_poll() {
            Some(NetState { text, finished }) => json!({ "state": { "text": text, "finished": finished } }).to_string(),
            None => json!({ "state": Value::Null }).to_string(),
        },
        "net_stop" => {
            port.net_stop();
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's DEV TOOLS domain over a port.
pub struct DevToolsDomain(Mutex<Box<dyn DevToolsPort + Send>>);

impl DevToolsDomain {
    pub fn new(port: Box<dyn DevToolsPort + Send>) -> DevToolsDomain {
        DevToolsDomain(Mutex::new(port))
    }
}

impl TileDomain for DevToolsDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

// ---- the real port ----

/// The machine for the signed-in person: their file rules (`Core::port_files`), the agent's own network checks and clock. It writes no file and holds no clipboard.
pub struct ServicesDevTools {
    core: Arc<dyn Core>,
    user: String,
    job: Option<Arc<iyakki_shared::devnet::Job>>,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ServicesDevTools {
    pub fn new(core: Arc<dyn Core>, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesDevTools {
        ServicesDevTools { core, user: user.to_string(), job: None, audit }
    }

    fn replace(&mut self, j: Arc<iyakki_shared::devnet::Job>) {
        if let Some(old) = self.job.replace(j) {
            old.stop();
        }
    }
}

impl DevToolsPort for ServicesDevTools {
    fn read_text_file(&mut self, path: &str, max: u64) -> Result<String, String> {
        // the person's file rules, the size check and the read are the core's: this program never opens the file
        let files = self.core.port_files();
        let meta = files.stat(&self.user, path).map_err(|e| format!("Cannot read {path}: {e}"))?;
        if !meta.is_file || meta.len > max {
            return Err(format!("{path} is not a file of at most {} MB.", max / 1024 / 1024));
        }
        let b = files.read(&self.user, path, max).map_err(|e| format!("Cannot read {path}: {e}"))?;
        String::from_utf8(b).map_err(|_| format!("{path} is not UTF-8 text."))
    }

    fn save_picture(&mut self, _name: &str, _bytes: &[u8]) -> Result<String, String> {
        Err("a picture is saved through the person's own files, which ask them first".into())
    }

    fn png_with_dpi(&mut self, _w: u32, _h: u32, _rgba: &[u8], _dpi: f32) -> Result<Vec<u8>, String> {
        Err("a PNG picture is made by the machine itself".into())
    }

    fn stamp(&mut self) -> String {
        let z = iyakki_clock::Zone::system_with(None);
        iyakki_clock::format(&z, iyakki_clock::now_unix(), "%Y%m%d-%H%M%S")
    }

    fn audit(&mut self, action: &str, detail: &str) {
        (self.audit)(action, detail);
    }

    fn net_ping(&mut self, host: &str, count: usize) -> Result<(), String> {
        let j = iyakki_shared::devnet::start_ping(host, count)?;
        self.replace(j);
        Ok(())
    }

    fn net_ports(&mut self, host: &str, spec: &str) -> Result<(), String> {
        let j = iyakki_shared::devnet::start_ports(host, spec)?;
        self.replace(j);
        Ok(())
    }

    fn net_poll(&mut self) -> Option<NetState> {
        let j = self.job.as_ref()?;
        let st = NetState { text: j.text(), finished: j.finished() };
        if st.finished {
            self.job = None;
        }
        Some(st)
    }

    fn net_stop(&mut self) {
        if let Some(j) = &self.job {
            j.stop();
        }
    }

    fn clipboard_paste(&mut self) -> Option<String> {
        None
    }

    fn clipboard_copy(&mut self, _text: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::devtools::MemDevTools;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn a_file_is_read_under_the_rules_the_stamp_and_the_audit_line_are_cleaned_and_unknown_calls_are_refused() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemDevTools::new();
        m.add_file("/home/x/notes.txt", "hello");
        assert_eq!(j(call_on(&mut m, &audit, "read_text", r#"{"path":"/home/x/notes.txt","max":100}"#))["text"], "hello");
        let e = j(call_on(&mut m, &audit, "read_text", r#"{"path":"/etc/shadow","max":100}"#));
        assert!(e["error"].as_str().unwrap().contains("/etc/shadow"), "the refusal names the file: {e}");
        assert!(j(call_on(&mut m, &audit, "stamp", "{}"))["text"].is_string());
        call_on(&mut m, &audit, "audit", &json!({ "action": "devtools.qr.save\nfake", "subject": "x".repeat(500) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
        assert!(call_on(&mut m, &audit, "write_file", "{}").is_err());
        assert!(call_on(&mut m, &audit, "read_text", "not json").is_err());
    }

    #[test]
    fn a_check_is_started_by_one_call_read_by_another_and_stopped_and_a_refusal_is_a_sentence() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemDevTools::new();
        m.script_net(&["Pinging 192.0.2.1", "64 bytes from 192.0.2.1", "--- done ---"]);
        assert_eq!(j(call_on(&mut m, &audit, "net_poll", "{}"))["state"], Value::Null, "nothing runs yet");
        assert_eq!(j(call_on(&mut m, &audit, "net_ping", r#"{"host":"192.0.2.1","count":5}"#)), json!({}));
        let mut last = Value::Null;
        for _ in 0..6 {
            last = j(call_on(&mut m, &audit, "net_poll", "{}"));
        }
        assert!(last["state"]["text"].as_str().unwrap().contains("64 bytes"), "{last}");
        assert_eq!(last["state"]["finished"], true);
        call_on(&mut m, &audit, "net_stop", "{}").unwrap();
        m.refuse_net(Some("Name not found"));
        assert_eq!(j(call_on(&mut m, &audit, "net_ports", r#"{"host":"nowhere.invalid","spec":"22"}"#))["error"], "Name not found");
        assert!(m.calls().iter().any(|c| c.contains("ping")), "{:?}", m.calls());
    }

    #[test]
    fn the_real_port_refuses_a_bad_port_list_in_words_has_no_state_before_a_check_and_never_writes_a_picture() {
        let fake = iyakki_core_fake::FakeCore::new();
        fake.port_files_fake().put("/home/admin/notes.txt", b"hello from a file");
        fake.port_files_fake().put("/home/admin/blob.bin", &[0xff, 0xfe, 0x00]);
        fake.port_files_fake().allow_read("admin", "/home/admin");
        let core: Arc<dyn Core> = Arc::new(fake);
        let mut p = ServicesDevTools::new(core, "admin", Arc::new(|_: &str, _: &str| {}));
        assert!(p.net_poll().is_none());
        p.net_stop();
        assert!(p.net_ports("127.0.0.1", "not a port").unwrap_err().contains("not a port"));
        assert!(p.net_poll().is_none());
        assert!(p.save_picture("a.svg", b"<svg/>").is_err());
        assert!(p.png_with_dpi(1, 1, &[0; 4], 96.0).is_err());
        assert!(p.stamp().len() == 15 && p.stamp().as_bytes()[8] == b'-', "{}", p.stamp());
        assert_eq!(p.read_text_file("/home/admin/notes.txt", 100).unwrap(), "hello from a file");
        assert!(p.read_text_file("/home/admin/notes.txt", 3).unwrap_err().contains("at most"), "a file over the limit is refused in words");
        assert!(p.read_text_file("/home/admin/blob.bin", 100).unwrap_err().contains("UTF-8"));
        let e = p.read_text_file("/definitely/not/here", 100).unwrap_err();
        assert!(e.contains("/definitely/not/here"), "{e}");
    }

    /// F-SDK-2364 (real part, 2026-12-15): the port over the REAL core (its files rules on a real home folder) and the REAL network check against a real listener on this machine's
    /// loopback: one port open, one closed. Not covered: ping, a host on the network, the browser tile asking.
    #[test]
    fn the_port_over_the_real_core_reads_a_real_home_file_and_checks_a_real_open_and_a_closed_port() {
        use iyakki_proxy::{Upstream, UpstreamResponse};
        struct Dead;
        impl Upstream for Dead {
            fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
                Err("offline".into())
            }
        }
        let root = iyakki_testkit::TestRoot::new("devtools-real");
        let svc = crate::services::Services::open(&root.dir("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        svc.on_login("amy", "amy-pass-123", false);
        let home = crate::scope::home_root_for_writes("amy", svc.dir());
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("notes.txt"), "hello from a real file").unwrap();
        struct People;
        impl iyakki_core_api::PolicySource for People {
            fn policy_of(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
                (user == "amy").then(|| iyakki_sec::policy::Role::Admin.template())
            }
        }
        let core: Arc<dyn Core> = Arc::new(crate::corehandle::AgentCore::new(svc).with_policies(Arc::new(People)));
        let lines: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let l2 = lines.clone();
        let mut p = ServicesDevTools::new(core, "amy", Arc::new(move |a: &str, d: &str| l2.lock().unwrap().push(format!("{a} {d}"))));
        assert_eq!(p.read_text_file(home.join("notes.txt").to_str().unwrap(), 100).unwrap(), "hello from a real file");
        assert!(p.read_text_file(home.join("notes.txt").to_str().unwrap(), 3).unwrap_err().contains("at most"));
        assert!(p.read_text_file(home.join("missing.txt").to_str().unwrap(), 100).is_err());
        let open = root.listener();
        let open_port = open.local_addr().unwrap().port();
        let closed_port = iyakki_testkit::closed_port();
        p.net_ports("127.0.0.1", &format!("{open_port},{closed_port}")).unwrap();
        let text = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match p.net_poll() {
            Some(s) if s.finished => Ok(s.text),
            Some(_) => Err("the check is still running".to_string()),
            None => Err("no check".to_string()),
        });
        assert!(text.contains(&format!("{open_port}  open")) && text.contains(&format!("{closed_port}  closed")), "{text}");
        assert!(p.net_poll().is_none(), "a finished check is let go");
        drop(open);
    }
}
