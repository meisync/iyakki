//! The core's cloud drive door (F-SDK-9910) over the REAL services (a real vault in a temp folder, the real HTTP client) against the fake Google: the whole Files-app path as the core
//! sees it. Nothing contacts the real Google.

use std::sync::Arc;
use std::time::Duration;

use iyakki_core_api::clouddrive::{DriveReply, DriveReq, GOOGLE};
use iyakki_core_api::Core;
use iyakki_proxy::https::UreqUpstream;
use iyakki_proxy::{Upstream, UpstreamResponse};

use crate::gdrive::{Endpoints, VAULT_ACCESS, VAULT_CLIENT_ID, VAULT_CLIENT_SECRET, VAULT_REFRESH};
use crate::gdrive_door::AgentCloudDrive;
use crate::gdrive_fake_tests::{FakeGoogle, CLIENT_ID, CLIENT_SECRET};
use crate::gdrive_tests::http_get;
use crate::services::Services;

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn svc(tag: &str) -> (Arc<Services>, std::path::PathBuf) {
    let d = crate::testdir::outside_project("gdrive-door", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let s = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    s.on_login("pat", "a-long-test-password", false);
    (s, d)
}

fn door(s: &Arc<Services>, fake: &FakeGoogle) -> AgentCloudDrive {
    AgentCloudDrive::with(s.clone(), Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))), Endpoints::under(&fake.base))
}

fn req(r: DriveReq) -> DriveReq {
    r
}

fn b64(b: &[u8]) -> String {
    iyakki_core_api::clouddrive::b64_encode(b)
}

#[test]
fn only_the_files_app_may_use_the_door_and_a_bad_request_is_refused_before_anything_goes_out() {
    let (s, _d) = svc("only");
    let fake = FakeGoogle::start();
    let d = door(&s, &fake);
    let st = DriveReq::Status { provider: GOOGLE.into() };
    assert_eq!(d.call("pat", "chat", &st).unwrap_err(), "Only the Files app can use Google Drive.");
    assert!(d.audit_lines().iter().any(|l| l.starts_with("refuse chat")));
    assert!(matches!(d.call("pat", "files", &st).unwrap(), DriveReply::Status(s) if !s.configured));
    assert!(d.call("pat", "files", &DriveReq::List { provider: GOOGLE.into(), dir: "../x".into() }).is_err());
    assert!(d.call("pat", "files", &DriveReq::Status { provider: "dropbox".into() }).is_err());
    let w = DriveReq::Write { provider: GOOGLE.into(), path: "a".into(), b64: "***".into(), replace: false };
    assert!(d.call("pat", "files", &w).is_err());
    assert!(fake.with(|f| f.log.is_empty()));
}

#[test]
fn the_whole_files_app_path_works_through_the_real_vault_and_nothing_secret_lands_on_disk_or_in_the_audit() {
    let (s, dir) = svc("full");
    let fake = FakeGoogle::start();
    let d = door(&s, &fake);
    let g = || GOOGLE.to_string();
    let call = |r: DriveReq| d.call("pat", "files", &req(r));
    // the owner's registration goes into the person's vault by name (Settings, Account, Vault)
    s.user_set("pat", VAULT_CLIENT_ID, CLIENT_ID).unwrap();
    s.user_set("pat", VAULT_CLIENT_SECRET, CLIENT_SECRET).unwrap();
    call(DriveReq::Switch { provider: g(), which: "place".into(), on: true }).unwrap();
    let DriveReply::Connect { address, card } = call(DriveReq::ConnectBegin { provider: g() }).unwrap() else { panic!() };
    assert!(card.contains("Google"));
    let (redirect, _) = fake.consent(&address);
    assert!(http_get(&redirect).contains("200"));
    let t = std::time::Instant::now();
    let account = loop {
        match call(DriveReq::ConnectPoll { provider: g() }).unwrap() {
            DriveReply::Poll { state, account, .. } if state == "done" => break account,
            DriveReply::Poll { state, words, .. } if state == "waiting" => assert!(t.elapsed().as_secs() < 5, "{words}"),
            other => panic!("{other:?}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(account.contains("Test Person"));
    // the tokens are in the person's vault and only there
    assert_eq!(&*s.user_get("pat", VAULT_ACCESS).unwrap(), "at-1");
    assert_eq!(&*s.user_get("pat", VAULT_REFRESH).unwrap(), "rt-1");
    // write, list, read, share, trash
    call(DriveReq::Write { provider: g(), path: "notes.txt".into(), b64: b64(b"hello"), replace: false }).unwrap();
    let DriveReply::Listing { entries, .. } = call(DriveReq::List { provider: g(), dir: String::new() }).unwrap() else { panic!() };
    assert_eq!(entries.iter().map(|e| (e.name.as_str(), e.size)).collect::<Vec<_>>(), [("notes.txt", 5)]);
    let DriveReply::Data { b64: got, .. } = call(DriveReq::Read { provider: g(), path: "notes.txt".into(), max: 1 << 20 }).unwrap() else { panic!() };
    assert_eq!(iyakki_core_api::clouddrive::b64_decode(&got).unwrap(), b"hello");
    assert!(call(DriveReq::ShareAsk { provider: g(), path: "notes.txt".into() }).unwrap_err().contains("switch"), "share is off by default");
    call(DriveReq::Switch { provider: g(), which: "share".into(), on: true }).unwrap();
    let DriveReply::Card { call: id, words } = call(DriveReq::ShareAsk { provider: g(), path: "notes.txt".into() }).unwrap() else { panic!() };
    assert!(words.contains("anyone"));
    assert!(matches!(call(DriveReq::ShareAnswer { provider: g(), call: id, approve: true }).unwrap(), DriveReply::Link { url } if url.starts_with("https://drive.google.com/")));
    let DriveReply::Done { words } = call(DriveReq::Delete { provider: g(), path: "notes.txt".into() }).unwrap() else { panic!() };
    assert!(words.contains("trash"));
    // a big file through the chunked path
    let big: Vec<u8> = (0..700_000u32).map(|i| (i % 253) as u8).collect();
    let DriveReply::Session { id } = call(DriveReq::UploadBegin { provider: g(), path: "big.bin".into(), total: big.len() as u64, replace: false }).unwrap() else { panic!() };
    let mut off = 0u64;
    for piece in big.chunks(250_000) {
        let DriveReply::Next { offset } = call(DriveReq::UploadChunk { provider: g(), session: id.clone(), offset: off, b64: b64(piece) }).unwrap() else { panic!() };
        off = offset;
    }
    call(DriveReq::UploadFinish { provider: g(), session: id }).unwrap();
    assert_eq!(fake.with(|f| f.find("big.bin").unwrap().bytes.clone()), big);
    // the audit: names and sizes, never a secret, a token or the sign-in address
    let log = d.audit_lines().join("\n");
    for needle in ["at-1", "rt-1", CLIENT_SECRET, CLIENT_ID, "code_challenge", "accounts", "hello", "127.0.0.1"] {
        assert!(!log.contains(needle), "{needle} in the audit:\n{log}");
    }
    assert!(log.contains("write notes.txt 5 bytes") && log.contains("trash notes.txt") && log.contains("signed in"), "{log}");
    // remove this drive: revoked and deleted
    let DriveReply::Done { words } = call(DriveReq::SignOut { provider: g() }).unwrap() else { panic!() };
    assert!(words.contains("revoked"));
    assert!(s.user_get("pat", VAULT_ACCESS).is_err() && s.user_get("pat", VAULT_REFRESH).is_err());
    // the whole data folder (state files, audit, vault files) holds none of the secret strings
    let root = dir.clone();
    let mut stack = vec![dir];
    let mut files = 0;
    let mut seen: Vec<String> = Vec::new();
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            let q = e.path();
            // a real tool the test started may unpack its own program under .cache (gate 2026-12-15: a Copilot CLI bundle holds the text `at-1`): not our data
            // Only BELOW the test's own folder: the gate's temp folder is itself under a `.cache` (~/.cache/iyakki-tmp-gate), and looking at the whole
            // path then skipped every file ("the scan did not look at svc/gdrive/pat/state.json (0 files)", gates of 2026-12-15).
            if q.strip_prefix(&root).unwrap_or(&q).components().any(|c| c.as_os_str() == ".cache") {
                continue;
            }
            if q.is_dir() {
                stack.push(q);
            } else if let Ok(bytes) = std::fs::read(&q) {
                files += 1;
                seen.push(q.to_string_lossy().replace('\\', "/"));
                let text = String::from_utf8_lossy(&bytes).into_owned();
                for needle in ["at-1", "at-2", "rt-1", CLIENT_SECRET] {
                    assert!(!text.contains(needle), "{needle} found in {}", q.display());
                }
            }
        }
    }
    // The scan must really have looked at the two files that hold this person's drive: the sign-in state and the vault file. (A bare count of
    // files was host-dependent: the tests here find exactly these two on the Mac mini at every commit tried, so the count of 3 never held there.)
    for needed in ["svc/gdrive/pat/state.json", "svc/vault/users/pat.afv"] {
        assert!(seen.iter().any(|f| f.ends_with(needed)), "the scan did not look at {needed} ({files} files: {seen:?})");
    }
}

#[test]
fn the_real_core_handle_serves_the_door_and_says_the_drive_is_not_set_up() {
    let (s, _d) = svc("handle");
    let core = crate::corehandle::AgentCore::new(s);
    let r = core.files().cloud_drive("pat", "files", &DriveReq::Status { provider: GOOGLE.into() }).unwrap();
    let DriveReply::Status(st) = r else { panic!() };
    assert!(!st.configured && st.note.contains(VAULT_CLIENT_ID));
    assert_eq!(core.files().cloud_drive("pat", "chat", &DriveReq::Status { provider: GOOGLE.into() }).unwrap_err(), "Only the Files app can use Google Drive.");
}

// ---- helpers the second round of F-SDK-9950 shares (gdrive_drive2_tests.rs)

pub fn svc_for_drive2(tag: &str) -> (Arc<Services>, std::path::PathBuf) {
    svc(tag)
}

pub fn door_for_drive2(s: &Arc<Services>, fake: &FakeGoogle) -> AgentCloudDrive {
    door(s, fake)
}

/// Put the registration in the person's vault, switch the place on and sign in against the fake.
pub fn connect_for_drive2(s: &Arc<Services>, d: &AgentCloudDrive, fake: &FakeGoogle) {
    s.user_set("pat", VAULT_CLIENT_ID, CLIENT_ID).unwrap();
    s.user_set("pat", VAULT_CLIENT_SECRET, CLIENT_SECRET).unwrap();
    let g = || GOOGLE.to_string();
    d.call("pat", "files", &DriveReq::Switch { provider: g(), which: "place".into(), on: true }).unwrap();
    let DriveReply::Connect { address, .. } = d.call("pat", "files", &DriveReq::ConnectBegin { provider: g() }).unwrap() else { panic!() };
    let (redirect, _) = fake.consent(&address);
    http_get(&redirect);
    iyakki_testkit::wait_until(Duration::from_secs(5), || matches!(d.call("pat", "files", &DriveReq::ConnectPoll { provider: g() }).unwrap(), DriveReply::Poll { state, .. } if state == "done"));
}
