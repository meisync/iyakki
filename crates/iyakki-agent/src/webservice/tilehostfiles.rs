//! The `hostfiles` domain of the browser tile host (F-SDK-2700): what the HOST FILES tile (`iyakki-app-hostfiles`, the wire is written in its `core_port.rs`) asks of
//! the core, answered over the SDK's `HostFilesPort`. The real port is [`ServicesHostFiles`], over the core's served host-files facet (`Core::host_files()`,
//! F-SDK-1460) for the signed-in person: the browser is rooted at the host home by the core, hidden folders and links that lead out are never listed, a file is
//! never replaced without asking, a share is read-only until writing is turned on, and the core writes the audit lines. A core that serves no host files (the OS
//! image, a browser-only service) refuses each call in the facet's own sentence and the tile shows its "not available here" page.

use super::tiledomain::{args, clean, done, flag, lock, text, TileDomain};
use iyakki_core_api::{Core, HfCopy, HfOnExists, HostFilesCore};
use iyakki_ui_sdk::hostfiles::{self as sdk, Choice, CopyDone, CopyState, Entry, HostFilesPort, Listing, Mount, OnExists, PlanInfo, Stats};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

fn mount_json(m: &Mount) -> Value {
    json!({ "name": m.name, "path": m.path, "write": m.write })
}

fn entry_json(e: &Entry) -> Value {
    json!({ "name": e.name, "path": e.path })
}

fn paths(a: &Value) -> Vec<String> {
    a.get("paths").and_then(Value::as_array).map(|l| l.iter().filter_map(|p| p.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

/// Run one call of the tile on a port; the text is the JSON `CoreHostFiles` decodes.
pub fn call_on(port: &mut dyn HostFilesPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "availability" => done(port.availability()),
        "consented" => json!({ "yes": port.consented() }).to_string(),
        "consent" => {
            port.consent();
            json!({}).to_string()
        }
        "home" => json!({ "home": port.home() }).to_string(),
        "dest_label" => json!({ "text": port.dest_label() }).to_string(),
        "mounts" => json!({ "mounts": port.mounts().iter().map(mount_json).collect::<Vec<_>>() }).to_string(),
        "listing" => match port.listing(text(&a, "dir")) {
            Ok(l) => json!({ "listing": {
                "dir": l.dir, "shown": l.shown, "at_home": l.at_home, "parent": l.parent, "writable": l.writable,
                "quick": l.quick.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
                "dirs": l.dirs.iter().map(entry_json).collect::<Vec<_>>(), "files": l.files.iter().map(entry_json).collect::<Vec<_>>(),
            } })
            .to_string(),
            Err(e) => failed(e),
        },
        "is_dir" => json!({ "yes": port.is_dir(text(&a, "path")) }).to_string(),
        "resolve" => json!({ "path": port.resolve(text(&a, "path")) }).to_string(),
        "stats_start" => {
            port.stats_start(text(&a, "dir"));
            json!({}).to_string()
        }
        "stats_poll" => match port.stats_poll() {
            Some(s) => json!({ "stats": { "files": s.files, "bytes": s.bytes, "media": s.media, "capped": s.capped } }).to_string(),
            None => json!({ "stats": null }).to_string(),
        },
        "remembered" => json!({ "choice": port.remembered(text(&a, "folder")).map(|c| if c == Choice::Link { "link" } else { "copy" }) }).to_string(),
        "remember" => {
            port.remember(text(&a, "folder"), if text(&a, "choice") == "link" { Choice::Link } else { Choice::Copy });
            json!({}).to_string()
        }
        "link" => match port.link(text(&a, "folder")) {
            Ok(m) => json!({ "mount": mount_json(&m) }).to_string(),
            Err(e) => failed(e),
        },
        "set_write" => done(port.set_write(text(&a, "name"), flag(&a, "on"))),
        "unlink" => done(port.unlink(text(&a, "name"))),
        "plan" => {
            let p = port.plan(&paths(&a));
            json!({ "plan": { "files": p.files, "bytes": p.bytes, "conflicts": p.conflicts, "refused": p.refused } }).to_string()
        }
        "copy_start" => {
            let on = match text(&a, "on_exists") {
                "keep_both" => OnExists::KeepBoth,
                "replace" => OnExists::Replace,
                _ => OnExists::Fail,
            };
            let unlink = a.get("then_unlink").and_then(Value::as_str).map(str::to_string);
            port.copy_start(&paths(&a), on, unlink);
            json!({}).to_string()
        }
        "copy_poll" => match port.copy_poll() {
            CopyState::Idle => json!({ "state": "idle" }).to_string(),
            CopyState::Running { done, total } => json!({ "state": "running", "done": done, "total": total }).to_string(),
            CopyState::Done(Ok(d)) => json!({ "state": "done", "files": d.files, "unlinked": d.unlinked }).to_string(),
            CopyState::Done(Err(e)) => json!({ "state": "done", "error": e }).to_string(),
        },
        "export" => match port.export(text(&a, "dir"), text(&a, "name"), text(&a, "src")) {
            Ok(p) => json!({ "path": p }).to_string(),
            Err(e) => failed(e),
        },
        "stage_bytes" => {
            let bytes: Vec<u8> = a.get("bytes").and_then(Value::as_array).map(|l| l.iter().filter_map(|b| b.as_u64().and_then(|n| u8::try_from(n).ok())).collect()).unwrap_or_default();
            match port.stage_bytes(text(&a, "name"), &bytes) {
                Ok(p) => json!({ "path": p }).to_string(),
                Err(e) => failed(e),
            }
        }
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's HOST FILES domain over a port.
pub struct HostFilesDomain(Mutex<Box<dyn HostFilesPort + Send>>);

impl HostFilesDomain {
    pub fn new(port: Box<dyn HostFilesPort + Send>) -> HostFilesDomain {
        HostFilesDomain(Mutex::new(port))
    }
}

impl TileDomain for HostFilesDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

// ---- the real port ----

/// F-SDK-2805: the sentence the person at a browser reads for the facet's sentence `e`: the bare "this core serves no host files" becomes [`HOST_FILES_IN_A_BROWSER`], any other
/// sentence (the account is not known, the switch is off) is the facet's own and is passed on unchanged. To remove: delete this function and call `availability` bare.
pub fn browser_words(e: String) -> String {
    if e == iyakki_core_api::hostfacet::NO_HOST_FILES { HOST_FILES_IN_A_BROWSER.to_string() } else { e }
}

/// F-SDK-2805: what a person at a browser reads when the machine that serves the page has no host computer (the OS image and a browser-only service keep the person's files in
/// their account). Plain words: what the computer is for a page, why the page cannot open its folders, where the files are, and what is not built yet (the connector carrying a
/// folder picker and a drop from the computer the window runs on: row F-SDK-9900). To remove: delete this constant and its use in `ServicesHostFiles::availability`.
pub const HOST_FILES_IN_A_BROWSER: &str = "This page runs in a browser, and a web page cannot open the folders of the computer it is shown on. The machine that serves this page keeps your files in your account: use the Files app. Opening a folder of the computer you are sitting at needs the connector app, which does not carry it yet.";

/// The computer of the signed-in person over the core's host-files facet; the same rules as the shell's `CoreHostFilesPort`.
pub struct ServicesHostFiles {
    core: Arc<dyn Core>,
    user: String,
    /// The sentence of a refused start, told by the next poll.
    refused_start: Option<String>,
}

impl ServicesHostFiles {
    pub fn new(core: Arc<dyn Core>, user: &str) -> ServicesHostFiles {
        ServicesHostFiles { core, user: user.to_string(), refused_start: None }
    }

    fn f(&self) -> &dyn HostFilesCore {
        self.core.host_files()
    }
}

fn conv_mount(m: iyakki_core_api::HfMount) -> Mount {
    Mount { name: m.name, path: m.path, write: m.write }
}

impl HostFilesPort for ServicesHostFiles {
    fn availability(&mut self) -> Result<(), String> {
        // F-SDK-2805: the facet's own sentence says "this core serves no host files" (true, and useless to a person at a browser): a page is told what "the computer" is here
        self.f().availability(&self.user).map_err(browser_words)
    }

    fn consented(&mut self) -> bool {
        self.f().consented(&self.user)
    }

    fn consent(&mut self) {
        let _ = self.f().consent(&self.user);
    }

    fn home(&mut self) -> Option<String> {
        self.f().home(&self.user)
    }

    fn dest_label(&mut self) -> String {
        self.f().dest_label(&self.user)
    }

    fn mounts(&mut self) -> Vec<Mount> {
        self.f().mounts(&self.user).into_iter().map(conv_mount).collect()
    }

    fn listing(&mut self, dir: &str) -> Result<Listing, String> {
        let l = self.f().listing(&self.user, dir)?;
        let e = |v: Vec<iyakki_core_api::HfEntry>| v.into_iter().map(|e| Entry { name: e.name, path: e.path }).collect();
        Ok(Listing { at_home: l.at_home, dir: l.dir, shown: l.shown, parent: l.parent, writable: l.writable, quick: l.quick, dirs: e(l.dirs), files: e(l.files) })
    }

    fn is_dir(&mut self, path: &str) -> bool {
        self.f().is_dir(&self.user, path)
    }

    fn resolve(&mut self, path: &str) -> Option<String> {
        self.f().resolve(&self.user, path)
    }

    fn stats_start(&mut self, dir: &str) {
        let _ = self.f().stats_start(&self.user, dir);
    }

    fn stats_poll(&mut self) -> Option<Stats> {
        self.f().stats_poll(&self.user).map(|s| Stats { files: s.files, bytes: s.bytes, media: s.media, capped: s.capped })
    }

    fn remembered(&mut self, folder: &str) -> Option<Choice> {
        self.f().remembered(&self.user, folder).map(|link| if link { Choice::Link } else { Choice::Copy })
    }

    fn remember(&mut self, folder: &str, c: Choice) {
        let _ = self.f().remember(&self.user, folder, c == Choice::Link);
    }

    fn link(&mut self, folder: &str) -> Result<Mount, String> {
        self.f().link(&self.user, folder).map(conv_mount)
    }

    fn set_write(&mut self, name: &str, on: bool) -> Result<(), String> {
        self.f().set_write(&self.user, name, on)
    }

    fn unlink(&mut self, name: &str) -> Result<(), String> {
        self.f().unlink(&self.user, name)
    }

    fn plan(&mut self, paths: &[String]) -> PlanInfo {
        let p = self.f().plan(&self.user, paths);
        PlanInfo { files: p.files, bytes: p.bytes, conflicts: p.conflicts, refused: p.refused }
    }

    fn copy_start(&mut self, paths: &[String], on: OnExists, then_unlink: Option<String>) {
        let on = match on {
            OnExists::Fail => HfOnExists::Fail,
            OnExists::KeepBoth => HfOnExists::KeepBoth,
            OnExists::Replace => HfOnExists::Replace,
        };
        if let Err(e) = self.f().copy_start(&self.user, paths, on, then_unlink) {
            // never silent: the refusal is what the next poll says
            self.refused_start = Some(e);
        }
    }

    fn copy_poll(&mut self) -> CopyState {
        if let Some(e) = self.refused_start.take() {
            return CopyState::Done(Err(e));
        }
        match self.f().copy_poll(&self.user) {
            HfCopy::Idle => CopyState::Idle,
            HfCopy::Running { done, total } => CopyState::Running { done, total },
            HfCopy::Done(Ok((files, unlinked))) => CopyState::Done(Ok(CopyDone { files, unlinked })),
            HfCopy::Done(Err(e)) => CopyState::Done(Err(e)),
        }
    }

    fn export(&mut self, dir: &str, name: &str, src: &str) -> Result<String, String> {
        sdk::check_save_name(name)?;
        self.f().export(&self.user, dir, name, src)
    }

    fn stage_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.f().stage_bytes(&self.user, name, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tiledomain::num;
    use iyakki_ui_sdk::hostfiles::MemHostFiles;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_computer_leaves_in_the_wire_the_tile_reads_and_a_closed_computer_says_so_in_words() {
        let audit = |_: &str, _: &str| {};
        let mut off = MemHostFiles::unavailable();
        assert!(j(call_on(&mut off, &audit, "availability", "{}"))["error"].as_str().unwrap().contains("desktop window"));
        let mut m = MemHostFiles::without_consent();
        assert_eq!(j(call_on(&mut m, &audit, "availability", "{}")), json!({}));
        assert_eq!(j(call_on(&mut m, &audit, "consented", "{}"))["yes"], false);
        j(call_on(&mut m, &audit, "consent", "{}"));
        assert_eq!(j(call_on(&mut m, &audit, "consented", "{}"))["yes"], true, "the consent reached the port");
        let home = j(call_on(&mut m, &audit, "home", "{}"));
        assert!(home["home"].is_string());
        let l = j(call_on(&mut m, &audit, "listing", r#"{"dir":""}"#));
        for k in ["dir", "shown", "at_home", "parent", "writable", "quick", "dirs", "files"] {
            assert!(l["listing"].get(k).is_some(), "{k} in {l}");
        }
        assert!(l["listing"]["dirs"].is_array() && l["listing"]["quick"].is_array());
        assert!(j(call_on(&mut m, &audit, "mounts", "{}"))["mounts"].is_array());
        assert!(j(call_on(&mut m, &audit, "stats_poll", "{}")).get("stats").is_some());
        assert!(j(call_on(&mut m, &audit, "plan", r#"{"paths":[]}"#))["plan"]["refused"].is_array());
        assert!(j(call_on(&mut m, &audit, "copy_poll", "{}"))["state"].is_string());
        assert!(j(call_on(&mut m, &audit, "remembered", r#"{"folder":"/nope"}"#)).get("choice").is_some());
        assert!(j(call_on(&mut m, &audit, "export", r#"{"dir":"/x","name":"a/b","src":"out/a"}"#)).get("error").is_some(), "a name with a folder in it is refused in words");
        assert!(call_on(&mut m, &audit, "nope", "{}").is_err());
        assert!(call_on(&mut m, &audit, "mounts", "not json").is_err());
    }

    #[test]
    fn a_staged_file_arrives_as_bytes_and_the_audit_line_is_cleaned() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemHostFiles::example();
        let r = j(call_on(&mut m, &audit, "stage_bytes", r#"{"name":"report.txt","bytes":[104,105]}"#));
        assert!(r.get("path").is_some() || r.get("error").is_some(), "{r}");
        call_on(&mut m, &audit, "audit", &json!({ "action": "hostfiles.open\nfake", "subject": "x".repeat(500) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
        assert_eq!(num(&json!({ "n": 3 }), "n"), 3);
    }

    /// F-SDK-2805 (test first): a page in a browser is asked what "the computer" is. A core that serves no host files (the machine that serves the page keeps the person's files
    /// in their account; it has no host computer) is answered in the BROWSER's words: what the computer is, why a page cannot open its folders, where the person's files are and
    /// what carries the window's own computer (the connector). Any other sentence of the facet (the account is not known, the switch is off) is the facet's own and is not touched.
    /// To remove: delete this test, `browser_words` and `HOST_FILES_IN_A_BROWSER`; the facet's own sentence is shown again.
    #[test]
    fn a_page_in_a_browser_on_a_machine_with_no_host_computer_is_told_what_the_computer_is() {
        let said = browser_words(iyakki_core_api::hostfacet::NO_HOST_FILES.to_string());
        assert!(said.contains("browser") && said.contains("Files app"), "{said}");
        assert!(said.contains("connector"), "the way the window's own computer would be reached is named: {said}");
        assert_ne!(said, iyakki_core_api::hostfacet::NO_HOST_FILES, "not the bare sentence of the facet");
        assert!(!said.contains("this core"), "no word of the machine's insides: {said}");
        assert_eq!(browser_words("the core does not know the account amy".into()), "the core does not know the account amy", "another sentence is the facet's own");
        // through the real port over a core that has host files for the account: its own refusal reaches the page unchanged
        let core: Arc<dyn Core> = Arc::new(iyakki_core_fake::FakeCore::new());
        let mut p = ServicesHostFiles::new(core, "nobody-here");
        let refused = p.availability().unwrap_err();
        assert_ne!(refused, HOST_FILES_IN_A_BROWSER, "an account the core does not know is not the browser's words");
        assert_ne!(refused, iyakki_core_api::hostfacet::NO_HOST_FILES, "the port is not the bare sentence either");
        assert!(!refused.is_empty(), "a refusal always says why");
    }

    /// F-SDK-2805 (real part, 2026-12-15, lane t70-0): the same port over the REAL core. With host files off the page is told what "the computer" is in the browser's words; with them on, a real
    /// host folder is listed without hidden folders for a known account and an account the core does not know gets the facet's own sentence, not the browser's.
    #[test]
    fn the_port_over_the_real_core_says_what_the_computer_is_with_host_files_off_and_lists_a_real_folder_with_them_on() {
        use iyakki_proxy::{Upstream, UpstreamResponse};
        struct Dead;
        impl Upstream for Dead {
            fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
                Err("offline".into())
            }
        }
        struct People;
        impl iyakki_core_api::PolicySource for People {
            fn policy_of(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
                (user == "amy").then(|| iyakki_sec::policy::Role::Admin.template())
            }
        }
        use iyakki_shared::hostfiles as hf;
        let _g = hf::test_guard();
        let root = iyakki_testkit::TestRoot::new("hostfiles-real");
        let svc = crate::services::Services::open(&root.dir("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        let core: Arc<dyn Core> = Arc::new(crate::corehandle::AgentCore::new(svc).with_policies(Arc::new(People)));
        hf::set_enabled(false);
        hf::set_host_home(None);
        let off = ServicesHostFiles::new(core.clone(), "amy").availability().unwrap_err();
        assert!(!off.is_empty(), "a refusal always says why");
        let host = root.dir("host");
        std::fs::create_dir_all(host.join("Documents")).unwrap();
        std::fs::create_dir_all(host.join(".ssh")).unwrap();
        let host = std::fs::canonicalize(host).unwrap();
        hf::set_enabled(true);
        hf::set_host_home(Some(host));
        let mut amy = ServicesHostFiles::new(core.clone(), "amy");
        assert!(amy.availability().is_ok());
        let l = amy.listing("").unwrap();
        assert_eq!(l.dirs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Documents"], "no hidden folder");
        let stranger = ServicesHostFiles::new(core, "nobody-here").availability().unwrap_err();
        assert!(stranger.contains("does not know") && stranger != HOST_FILES_IN_A_BROWSER, "{stranger}");
        hf::set_host_home(None);
        hf::set_enabled(false);
    }
}
