//! The remote client mode tools over the real backend and a temporary data folder: the status is free, a change asks, the machine default is for
//! administrators and has a hard card no session grant covers, a person changes only their own choice, and a frame refuses a private address.

use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::agent::{Risk, Tools};
use iyakki_shared::agent::NoTools;
use crate::remotemodetools::*;
use iyakki_shared::remotemodes::{Mode, ModeBook, EXPERIMENTAL};

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::path::PathBuf::from("/tmp").join(format!("iyk-rmt-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tools(d: &std::path::Path, user: &str, admin: bool) -> (RemoteModeTools, Arc<Mutex<Vec<String>>>) {
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = lines.clone();
    let who = user.to_string();
    let backend = RealBackend { dir: d.to_path_buf(), user: user.into(), admin, audit: Arc::new(move |a, b| sink.lock().unwrap().push(format!("{who} {a} {b}"))) };
    (RemoteModeTools::new(Arc::new(NoTools), Arc::new(backend)), lines)
}

#[test]
fn four_tools_the_status_is_free_and_the_rest_ask() {
    let d = dir("defs");
    let (t, _) = tools(&d, "ann", true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|x| x.spec.name == n).map(|x| x.risk);
    assert_eq!(risk(STATUS_TOOL), Some(Risk::Safe));
    for n in [SET_TOOL, FRAME_OPEN_TOOL, ALLOW_TOOL] {
        assert_eq!(risk(n), Some(Risk::Ask), "{n}");
    }
    assert_eq!(defs.iter().filter(|d| is_remote_mode_tool(&d.spec.name)).count(), 4);
    assert!(defs.iter().find(|x| x.spec.name == STATUS_TOOL).unwrap().spec.description.contains(EXPERIMENTAL));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_status_names_the_label_the_default_and_why_a_mode_is_not_ready() {
    let d = dir("status");
    let (t, _) = tools(&d, "ann", false);
    let s = t.call(STATUS_TOOL, &json!({})).unwrap();
    assert!(s.contains(EXPERIMENTAL) && s.contains("Machine default: Screen picture"), "{s}");
    // nothing installed the front end's readiness in a test: every mode says so, with the stable code
    assert!(s.contains("not ready (mode_remote_off)"), "{s}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_person_sets_only_their_own_choice_and_it_is_audited_with_old_and_new() {
    let d = dir("own");
    let (ann, ann_lines) = tools(&d, "ann", false);
    let (bob, _) = tools(&d, "bob", false);
    let out = ann.call(SET_TOOL, &json!({"mode": "frame"})).unwrap();
    assert!(out.contains("Your own choice: Frame"), "{out}");
    assert_eq!(ann_lines.lock().unwrap().clone(), vec!["ann remote.mode.set own choice machine default -> frame".to_string()]);
    assert!(bob.call(STATUS_TOOL, &json!({})).unwrap().contains("You follow the machine default"), "bob does not share ann's choice");
    ann.call(SET_TOOL, &json!({"mode": "default"})).unwrap();
    assert!(ann.call(STATUS_TOOL, &json!({})).unwrap().contains("You follow the machine default"));
    let book_file = std::fs::read_to_string(d.join("remote-modes.json")).unwrap();
    assert!(!book_file.contains("bob"), "{book_file}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_machine_default_is_for_administrators_and_has_a_hard_card_no_session_grant_covers() {
    let d = dir("machine");
    let (guest, _) = tools(&d, "gus", false);
    let args = json!({"mode": "browser", "scope": "machine"});
    assert_eq!(guest.refusal(SET_TOOL, &args), Some(iyakki_shared::remotemodes::ADMIN_ONLY.to_string()));
    assert!(guest.call(SET_TOOL, &args).unwrap_err().contains("Only administrators"), "the call refuses too, not only the card");
    let (admin, lines) = tools(&d, "ann", true);
    assert_eq!(admin.refusal(SET_TOOL, &args), None);
    assert!(admin.grant_blocker(SET_TOOL, &args).is_some_and(|w| w.contains("always asks")), "a session grant never covers the machine default");
    assert!(admin.grant_blocker(SET_TOOL, &json!({"mode": "frame"})).is_none(), "the person's own choice may be covered by a grant");
    assert!(iyakki_shared::toolpolicy::hard_ask(SET_TOOL, &args).is_some() && iyakki_shared::toolpolicy::hard_ask(SET_TOOL, &json!({"mode": "pixel"})).is_none());
    assert!(!admin.approved_always(SET_TOOL) && admin.approved_always(STATUS_TOOL));
    let p = admin.preview(SET_TOOL, &args).unwrap();
    assert!(p.contains("applies to everyone") && p.contains(EXPERIMENTAL) && p.contains("Now: Screen picture") && p.contains("After: My browser"), "{p}");
    admin.call(SET_TOOL, &args).unwrap();
    assert_eq!(lines.lock().unwrap().clone(), vec!["ann remote.mode.set machine default pixel -> browser".to_string()]);
    assert_eq!(ModeBook::open(&d, Arc::new(Quiet)).machine_default(), Mode::Browser);
    assert!(guest.refusal(SET_TOOL, &json!({"mode": "vnc"})).is_some(), "an unknown word is refused before a card");
    assert!(admin.refusal(SET_TOOL, &json!({"mode": "default", "scope": "machine"})).is_some());
    let _ = std::fs::remove_dir_all(&d);
}

struct Quiet;
impl iyakki_shared::remotemodes::ModeEnv for Quiet {
    fn readiness(&self, _: Mode, _: &str) -> iyakki_shared::remotemodes::Readiness {
        iyakki_shared::remotemodes::Readiness::ready()
    }
    fn is_admin(&self, _: &str) -> bool {
        false
    }
    fn audit(&self, _: &str, _: &str, _: &str) {}
}

#[test]
fn allowing_a_private_host_is_for_administrators_hard_and_audited() {
    let d = dir("allow");
    let (guest, _) = tools(&d, "gus", false);
    assert!(guest.refusal(ALLOW_TOOL, &json!({"host": "nas.local"})).unwrap().contains("Only administrators"));
    assert!(guest.call(ALLOW_TOOL, &json!({"host": "nas.local"})).is_err());
    let (admin, lines) = tools(&d, "ann", true);
    assert!(admin.refusal(ALLOW_TOOL, &json!({"host": "http://x/y"})).is_some(), "a host, not an address");
    assert!(admin.grant_blocker(ALLOW_TOOL, &json!({"host": "nas.local"})).is_some());
    assert!(admin.call(ALLOW_TOOL, &json!({"host": "NAS.local"})).unwrap().contains("nas.local"));
    assert!(iyakki_remoteframe::AllowedHosts::new(&d).contains("nas.local"));
    admin.call(ALLOW_TOOL, &json!({"host": "nas.local", "on": false})).unwrap();
    assert!(!iyakki_remoteframe::AllowedHosts::new(&d).contains("nas.local"));
    assert_eq!(lines.lock().unwrap().clone(), vec!["ann remote.frame.allow host=nas.local".to_string(), "ann remote.frame.forget host=nas.local".to_string()]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_frame_tool_says_so_when_frames_are_not_running_and_refuses_a_private_address_when_they_are() {
    struct Web;
    impl iyakki_web::Fetch for Web {
        fn get(&self, u: &iyakki_web::Url) -> Result<iyakki_web::Response, String> {
            Ok(iyakki_web::Response { status: 200, content_type: "text/html".into(), body: format!("<html><head><title>{}</title></head><body><p>hello</p></body></html>", u.host).into_bytes(), ..iyakki_web::Response::default() })
        }
    }
    struct Env;
    impl iyakki_remoteframe::FrameEnv for Env {
        fn host_allowed(&self, _: &str) -> bool {
            false
        }
        fn resolve(&self, _: &str) -> Vec<std::net::IpAddr> {
            Vec::new()
        }
        fn audit(&self, _: &str, _: &str, _: &str) {}
        fn now_ms(&self) -> u64 {
            0
        }
    }
    let d = dir("frame");
    let (t, _) = tools(&d, "ann", false);
    let a = json!({"address": "https://example.org/"});
    assert!(iyakki_remoteframe::global().is_none(), "no other test installs a frame in this process");
    assert!(t.call(FRAME_OPEN_TOOL, &a).unwrap_err().contains("not running"));
    iyakki_remoteframe::install(Arc::new(iyakki_remoteframe::RemoteFrame::new(Arc::new(Web), Arc::new(Env))));
    let out = t.call(FRAME_OPEN_TOOL, &a).unwrap();
    assert!(out.contains("example.org") && out.contains("/frame/") && out.contains(EXPERIMENTAL), "{out}");
    let e = t.call(FRAME_OPEN_TOOL, &json!({"address": "http://192.168.1.1/"})).unwrap_err();
    assert!(e.contains("frame_private_host"), "{e}");
    assert_eq!(t.refusal(FRAME_OPEN_TOOL, &json!({})), Some("say the address to open".to_string()));
    let _ = std::fs::remove_dir_all(&d);
}

/// A bottom that keeps a short grant, like the screen tool: "always" for `shot` makes the grant and answers "not for the run".
#[derive(Default)]
struct Granting {
    granted: std::sync::atomic::AtomicBool,
}

impl Tools for Granting {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &serde_json::Value) -> Result<String, String> {
        Err(format!("unknown tool {name}"))
    }
    fn describe(&self, name: &str, _: &serde_json::Value) -> String {
        name.into()
    }
    fn pre_approved(&self, name: &str) -> bool {
        name == "shot" && self.granted.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn approved_always(&self, name: &str) -> bool {
        if name == "shot" {
            self.granted.store(true, std::sync::atomic::Ordering::SeqCst);
            return false;
        }
        true
    }
}

#[test]
fn the_grants_the_tools_underneath_keep_pass_through_and_the_own_tools_never_get_one() {
    // regression 2026-11-29: `approved_always` answered for every tool, so the screen's "Allow for 5 minutes" was never made
    let d = dir("grants");
    let bottom = Arc::new(Granting::default());
    let backend = RealBackend { dir: d.clone(), user: "ann".into(), admin: false, audit: Arc::new(|_, _| {}) };
    let t = RemoteModeTools::new(bottom.clone(), Arc::new(backend));
    assert!(!t.pre_approved("shot"));
    assert!(!t.approved_always("shot"), "the bottom's answer comes back");
    assert!(bottom.granted.load(std::sync::atomic::Ordering::SeqCst), "the call reached the bottom");
    assert!(t.pre_approved("shot"));
    assert!(t.approved_always("something_else"), "the bottom's default for a tool it does not know");
    // this wrapper's own tools: the status is free to keep, a change is never kept for the run, and none is covered by an earlier grant
    assert!(t.approved_always(STATUS_TOOL));
    for n in [SET_TOOL, FRAME_OPEN_TOOL, ALLOW_TOOL] {
        assert!(!t.approved_always(n) && !t.pre_approved(n), "{n}");
    }
    let _ = std::fs::remove_dir_all(&d);
}
