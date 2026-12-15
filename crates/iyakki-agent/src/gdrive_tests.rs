//! The Google Drive connector (F-SDK-9910) against the FAKE Google of `gdrive_fake_tests.rs`, over a real loopback socket with the real HTTP client. Every test here was written
//! before the code (see docs/development/TDD-RULE.md). What they prove: the connector's side of the protocol as the documentation writes it. What they do NOT prove: that Google
//! behaves the same. No real Google call is made anywhere in this file.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_core_api::clouddrive::{SWITCH_PLACE, SWITCH_READONLY, SWITCH_SHARE};
use iyakki_proxy::https::UreqUpstream;
use zeroize::Zeroizing;

use crate::gdrive::{DriveClient, Endpoints, Poll, VAULT_ACCESS, VAULT_CLIENT_ID, VAULT_CLIENT_SECRET, VAULT_REFRESH};
use crate::gdrive_fake_tests::{FakeGoogle, CLIENT_ID, CLIENT_SECRET, DOC, FOLDER};
use crate::remotefiles::Secrets;

#[derive(Default)]
pub struct MemSecrets(Mutex<std::collections::BTreeMap<String, String>>);

impl Secrets for MemSecrets {
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().keys().cloned().collect()
    }
    fn get(&self, name: &str) -> Result<Zeroizing<String>, String> {
        self.0.lock().unwrap().get(name).cloned().map(Zeroizing::new).ok_or_else(|| format!("no {name}"))
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

pub struct Rig {
    pub fake: FakeGoogle,
    pub secrets: Arc<MemSecrets>,
    pub dir: PathBuf,
    pub c: Arc<DriveClient>,
    pub clock: Arc<AtomicU64>,
    pub sleeps: Arc<Mutex<Vec<u64>>>,
}

pub fn rig(tag: &str) -> Rig {
    let fake = FakeGoogle::start();
    let secrets = Arc::new(MemSecrets::default());
    let dir = crate::testdir::outside_project("gdrive", tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clock = Arc::new(AtomicU64::new(1_800_000_000));
    let sleeps = Arc::new(Mutex::new(Vec::new()));
    let (c2, s2) = (clock.clone(), sleeps.clone());
    let c = Arc::new(DriveClient::new(
        Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))),
        secrets.clone(),
        Endpoints::under(&fake.base),
        dir.clone(),
        Arc::new(move || c2.load(Ordering::SeqCst)),
        Arc::new(move |ms| s2.lock().unwrap().push(ms)),
    ));
    Rig { fake, secrets, dir, c, clock, sleeps }
}

pub fn http_get(url: &str) -> String {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    let mut s = TcpStream::connect(host).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}

pub fn wait_poll(c: &DriveClient) -> Poll {
    let t = Instant::now();
    loop {
        match c.connect_poll() {
            Poll::Waiting if t.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(20)),
            other => return other,
        }
    }
}

/// Configure, switch the place on, sign in through the fake consent page.
pub fn connected(tag: &str) -> Rig {
    let r = rig(tag);
    r.secrets.set(VAULT_CLIENT_ID, CLIENT_ID).unwrap();
    r.secrets.set(VAULT_CLIENT_SECRET, CLIENT_SECRET).unwrap();
    r.c.set_switch(SWITCH_PLACE, true).unwrap();
    let (addr, _card) = r.c.connect_begin().unwrap();
    let (redirect, _) = r.fake.consent(&addr);
    let page = http_get(&redirect);
    assert!(page.contains("200"), "{page}");
    assert!(matches!(wait_poll(&r.c), Poll::Done(_)));
    r
}

fn all_names(r: &Rig, dir: &str) -> Vec<String> {
    r.c.list(dir).unwrap().0.into_iter().map(|e| e.name).collect()
}

#[test]
fn pkce_challenge_is_the_rfc_7636_example_and_each_pair_is_new() {
    assert_eq!(crate::gdrive_oauth::pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    let (a, b) = (crate::gdrive_oauth::pkce(), crate::gdrive_oauth::pkce());
    assert_ne!(a.verifier, b.verifier);
    assert!((43..=128).contains(&a.verifier.len()), "{}", a.verifier.len());
    assert!(a.verifier.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    assert_eq!(a.challenge, crate::gdrive_oauth::pkce_challenge(&a.verifier));
    let (s1, s2) = (crate::gdrive_oauth::random_token(24), crate::gdrive_oauth::random_token(24));
    assert!(s1.len() >= 24 && s1 != s2);
}

#[test]
fn the_real_google_addresses_are_the_default_and_a_test_base_moves_all_of_them() {
    let g = Endpoints::google();
    assert_eq!(g.auth, "https://accounts.google.com/o/oauth2/v2/auth");
    assert_eq!(g.token, "https://oauth2.googleapis.com/token");
    assert_eq!(g.revoke, "https://oauth2.googleapis.com/revoke");
    assert_eq!(g.api, "https://www.googleapis.com/drive/v3");
    assert_eq!(g.upload, "https://www.googleapis.com/upload/drive/v3");
    let t = Endpoints::under("http://127.0.0.1:9");
    assert!([&t.auth, &t.token, &t.revoke, &t.api, &t.upload].iter().all(|u| u.starts_with("http://127.0.0.1:9/")));
}

#[test]
fn before_the_owners_registration_is_in_the_vault_the_status_says_where_to_put_it_and_no_sign_in_starts() {
    let r = rig("unconfigured");
    let s = r.c.status();
    assert!(!s.configured && !s.connected && !s.enabled && !s.share_enabled);
    assert!(s.note.contains(VAULT_CLIENT_ID) && s.note.contains(VAULT_CLIENT_SECRET) && s.note.contains("Settings"), "{}", s.note);
    let e = r.c.connect_begin().unwrap_err();
    assert!(e.contains(VAULT_CLIENT_ID), "{e}");
    assert!(r.fake.with(|f| f.log.is_empty()), "nothing went out");
}

#[test]
fn the_sign_in_uses_pkce_a_checked_state_and_one_loopback_callback_and_keeps_tokens_only_in_the_vault() {
    let r = rig("signin");
    r.secrets.set(VAULT_CLIENT_ID, CLIENT_ID).unwrap();
    r.secrets.set(VAULT_CLIENT_SECRET, CLIENT_SECRET).unwrap();
    let (addr, card) = r.c.connect_begin().unwrap();
    assert!(card.contains("Google") && card.contains("files this app creates"), "{card}");
    assert!(addr.starts_with(&format!("{}/", r.fake.base)), "{addr}");
    assert!(r.c.status().waiting);
    // a request with the wrong state is refused and the listener stays open
    let redirect_ok = r.fake.consent(&addr).0;
    let (base, q) = redirect_ok.split_once('?').unwrap();
    let wrong = format!("{base}?code=whatever&state=not-the-state");
    assert!(http_get(&wrong).contains("400"), "a wrong state is refused");
    assert_eq!(r.c.connect_poll(), Poll::Waiting);
    // the right one finishes it
    assert!(http_get(&format!("{base}?{q}")).contains("200"));
    let p = wait_poll(&r.c);
    assert_eq!(p, Poll::Done("Test Person (test.person@example.invalid)".into()));
    // the token endpoint saw the PKCE verifier (the fake checks it against the challenge)
    assert_eq!(r.fake.with(|f| f.token_calls), 1);
    assert_eq!(&*r.secrets.get(VAULT_ACCESS).unwrap(), "at-1");
    assert_eq!(&*r.secrets.get(VAULT_REFRESH).unwrap(), "rt-1");
    // one use: the port is closed once the sign-in is over
    let port: u16 = base.rsplit(':').next().unwrap().split('/').next().unwrap().parse().unwrap();
    assert!(crate::testdir::port_is_closed(port), "the listener lives only for the sign-in");
    let s = r.c.status();
    assert!(s.connected && !s.waiting && s.account.contains("Test Person"));
    assert_eq!(r.fake.with(|f| f.scope_seen.clone()), vec!["https://www.googleapis.com/auth/drive.file".to_string()]);
    assert!(s.scope_words.contains("only files this app creates"), "{}", s.scope_words);
}

#[test]
fn a_cancelled_sign_in_closes_the_port_and_a_refused_consent_says_so_in_words() {
    let r = rig("cancel");
    r.secrets.set(VAULT_CLIENT_ID, CLIENT_ID).unwrap();
    r.secrets.set(VAULT_CLIENT_SECRET, CLIENT_SECRET).unwrap();
    let (addr, _) = r.c.connect_begin().unwrap();
    let redirect = r.fake.consent(&addr).0;
    let port: u16 = redirect.split("127.0.0.1:").nth(1).unwrap().split('/').next().unwrap().parse().unwrap();
    r.c.connect_cancel();
    iyakki_testkit::wait::wait_until(iyakki_testkit::wait::BUDGET, || crate::testdir::port_is_closed(port) && !r.c.status().waiting);
    // the person said no on Google's page: the redirect carries error=access_denied
    let (addr2, _) = r.c.connect_begin().unwrap();
    let redirect2 = r.fake.consent(&addr2).0;
    let (base, q) = redirect2.split_once('?').unwrap();
    let state = q.split('&').find_map(|kv| kv.strip_prefix("state=")).unwrap();
    http_get(&format!("{base}?error=access_denied&state={state}"));
    match wait_poll(&r.c) {
        Poll::Failed(w) => assert!(w.contains("not allowed") && !w.contains("access_denied"), "{w}"),
        other => panic!("{other:?}"),
    }
    assert!(r.secrets.get(VAULT_ACCESS).is_err());
}

#[test]
fn the_token_is_refreshed_sixty_seconds_early_and_once_after_a_401() {
    let r = connected("refresh");
    r.fake.with(|f| f.add_file("root", "a.txt", "text/plain", b"hi"));
    assert_eq!(all_names(&r, ""), ["a.txt"]);
    assert_eq!(r.fake.with(|f| f.token_calls), 1);
    // 3541 s later: inside the last 60 s of a 3600 s token -> refreshed before the call
    r.clock.fetch_add(3541, Ordering::SeqCst);
    assert_eq!(all_names(&r, ""), ["a.txt"]);
    assert_eq!(r.fake.with(|f| f.token_calls), 2);
    assert_eq!(&*r.secrets.get(VAULT_ACCESS).unwrap(), "at-2");
    // Google drops the token early: the first call answers 401, one refresh, the call is repeated once
    r.fake.with(|f| f.expire_access_once = true);
    assert_eq!(all_names(&r, ""), ["a.txt"]);
    assert_eq!(r.fake.with(|f| f.token_calls), 3);
}

#[test]
fn when_google_ends_the_grant_the_vault_entries_go_and_the_person_is_told_to_connect_again() {
    let r = connected("revoked-elsewhere");
    r.fake.with(|f| f.revoked.push("rt-1".into()));
    r.clock.fetch_add(4000, Ordering::SeqCst);
    let e = r.c.list("").unwrap_err();
    assert!(e.contains("Connect Google Drive again") && !e.contains("invalid_grant"), "{e}");
    assert!(r.secrets.get(VAULT_ACCESS).is_err() && r.secrets.get(VAULT_REFRESH).is_err());
    assert!(!r.c.status().connected);
    // the registration (client id and secret) is not touched
    assert!(r.secrets.get(VAULT_CLIENT_ID).is_ok());
}

#[test]
fn removing_the_drive_revokes_at_google_and_deletes_every_token() {
    let r = connected("signout");
    let words = r.c.sign_out().unwrap();
    assert!(words.contains("revoked") && words.contains("myaccount.google.com/permissions"), "{words}");
    assert_eq!(r.fake.with(|f| f.revoked.clone()), vec!["rt-1".to_string()]);
    assert!(r.secrets.get(VAULT_ACCESS).is_err() && r.secrets.get(VAULT_REFRESH).is_err());
    assert!(!r.c.status().connected);
    assert!(r.c.list("").is_err());
}

#[test]
fn a_listing_pages_through_everything_folders_first_native_docs_with_their_export_extension() {
    let r = connected("list");
    r.fake.with(|f| {
        let d = f.add_file("root", "Docs", FOLDER, b"");
        for i in 0..230 {
            f.add_file(&d, &format!("n{i:03}.txt"), "text/plain", b"x");
        }
        f.add_file("root", "zeta.txt", "text/plain", b"12345");
        f.add_file("root", "Plan", DOC, b"notes");
        f.add_file("root", "gone.txt", "text/plain", b"x");
        let id = f.find("gone.txt").unwrap().id.clone();
        f.files.iter_mut().find(|x| x.id == id).unwrap().trashed = true;
    });
    let (top, truncated) = r.c.list("").unwrap();
    assert!(!truncated);
    let names: Vec<_> = top.iter().map(|e| (e.name.as_str(), e.is_dir, e.size)).collect();
    assert_eq!(names, [("Docs", true, 0), ("Plan.docx", false, 0), ("zeta.txt", false, 5)], "trashed files are not listed");
    let (inner, _) = r.c.list("Docs").unwrap();
    assert_eq!(inner.len(), 230, "every page was read");
    assert!(r.fake.with(|f| f.log.iter().filter(|l| *l == "GET /drive/v3/files").count()) >= 4, "paged with a token");
    assert!(top[1].modified.is_some());
    assert!(r.c.list("Nothing").unwrap_err().contains("not there"));
}

#[test]
fn a_read_checks_the_md5_and_a_google_doc_is_exported_never_downloaded_raw() {
    let r = connected("read");
    r.fake.with(|f| {
        f.add_file("root", "a.txt", "text/plain", b"hello drive");
        f.add_file("root", "Plan", DOC, b"notes");
    });
    let (b, note) = r.c.read("a.txt", 1 << 20).unwrap();
    assert_eq!(b, b"hello drive");
    assert!(note.is_empty(), "{note}");
    let (doc, note) = r.c.read("Plan.docx", 1 << 20).unwrap();
    assert!(String::from_utf8_lossy(&doc).starts_with("EXPORT[application/vnd.openxmlformats-officedocument.wordprocessingml.document]:"));
    assert!(note.contains("exported"), "{note}");
    assert!(r.c.read("a.txt", 4).unwrap_err().contains("bigger"), "a file over the limit is refused, never cut");
    r.fake.with(|f| f.corrupt_md5 = true);
    let e = r.c.read("a.txt", 1 << 20).unwrap_err();
    assert!(e.contains("did not arrive intact") && !e.contains('{'), "{e}");
}

#[test]
fn a_small_write_is_one_upload_checked_by_md5_and_never_replaces_without_being_told() {
    let r = connected("write");
    r.fake.with(|f| {
        f.add_file("root", "Docs", FOLDER, b"");
        f.add_file("root", "Plan", DOC, b"x");
    });
    let w = r.c.write("Docs/new.txt", b"hello", false).unwrap();
    assert!(w.contains("new.txt"), "{w}");
    assert_eq!(r.fake.with(|f| f.find("new.txt").unwrap().bytes.clone()), b"hello");
    assert_eq!(r.c.write("Docs/new.txt", b"again", false).unwrap_err(), "There is already a file with that name.");
    r.c.write("Docs/new.txt", b"again", true).unwrap();
    assert_eq!(r.fake.with(|f| f.find("new.txt").unwrap().bytes.clone()), b"again");
    assert_eq!(r.fake.with(|f| f.files.iter().filter(|x| x.name == "new.txt").count()), 1, "replace updates in place");
    let e = r.c.write("Missing/x.txt", b"x", false).unwrap_err();
    assert!(e.contains("Missing") && e.contains("not there"), "{e}");
    let e = r.c.write("Plan.docx", b"x", true).unwrap_err();
    assert!(e.contains("never written as a Google document") || e.contains("Google Docs"), "{e}");
    r.fake.with(|f| f.corrupt_md5 = true);
    let e = r.c.write("Docs/two.txt", b"zzz", false).unwrap_err();
    assert!(e.contains("does not match") && !e.contains('{'), "{e}");
}

#[test]
fn a_big_upload_goes_in_256_kib_multiples_and_a_503_in_the_middle_resumes_where_google_holds_it() {
    let r = connected("resumable");
    let data: Vec<u8> = (0..(900 * 1024)).map(|i| (i % 251) as u8).collect();
    let s = r.c.upload_begin("big.bin", data.len() as u64, false).unwrap();
    r.fake.with(|f| f.fail_put_with_503 = 1);
    // the app sends pieces of its own size (300 KB, not a multiple of 256 KiB)
    let mut off = 0u64;
    for piece in data.chunks(300_000) {
        off = r.c.upload_chunk(&s, off, piece).unwrap();
    }
    assert_eq!(off, data.len() as u64);
    assert_eq!(r.c.upload_next(&s).unwrap(), data.len() as u64);
    // a wrong offset says where to continue
    let e = r.c.upload_chunk(&s, 5, b"x").unwrap_err();
    assert!(e.contains(&format!("continues from byte {}", data.len())), "{e}");
    r.c.upload_finish(&s).unwrap();
    assert_eq!(r.fake.with(|f| f.find("big.bin").unwrap().bytes.clone()), data);
    assert_eq!(r.fake.with(|f| f.fail_put_with_503), 0, "the 503 was really hit");
    assert!(r.fake.with(|f| f.log.iter().any(|l| l == "PUT /upload/session/s1")));
    assert!(r.sleeps.lock().unwrap().iter().any(|ms| *ms >= 500), "the retry waited");
    // finishing early is refused in words
    let s2 = r.c.upload_begin("short.bin", 10, false).unwrap();
    r.c.upload_chunk(&s2, 0, b"abc").unwrap();
    assert!(r.c.upload_finish(&s2).unwrap_err().contains("3 of 10"));
}

#[test]
fn a_delete_goes_to_the_trash_and_says_so_and_nothing_is_removed_for_good() {
    let r = connected("trash");
    r.fake.with(|f| f.add_file("root", "old.txt", "text/plain", b"x"));
    let w = r.c.delete("old.txt").unwrap();
    assert!(w.contains("trash") && w.contains("30 days"), "{w}");
    r.fake.with(|f| {
        assert!(f.files.iter().any(|x| x.name == "old.txt" && x.trashed), "marked trashed, still there");
        assert!(!f.log.iter().any(|l| l.starts_with("DELETE")), "no permanent delete is ever sent");
    });
    assert!(r.c.list("").unwrap().0.is_empty());
    assert!(r.c.delete("old.txt").unwrap_err().contains("not there"));
}

#[test]
fn rename_move_copy_and_make_folder_work_inside_the_drive() {
    let r = connected("moves");
    r.fake.with(|f| {
        f.add_file("root", "a.txt", "text/plain", b"AAA");
    });
    r.c.make_dir("Box").unwrap();
    assert_eq!(r.c.make_dir("Box").unwrap_err(), "There is already a file with that name.");
    r.c.move_to("a.txt", "Box/b.txt").unwrap();
    assert_eq!(all_names(&r, "Box"), ["b.txt"]);
    assert!(all_names(&r, "").iter().all(|n| n != "a.txt"));
    r.c.copy("Box/b.txt", "c.txt").unwrap();
    assert_eq!(r.fake.with(|f| f.find("c.txt").unwrap().bytes.clone()), b"AAA");
    assert_eq!(r.c.copy("Box/b.txt", "c.txt").unwrap_err(), "There is already a file with that name.");
}

#[test]
fn a_share_link_needs_its_own_switch_default_off_and_its_own_card_and_works_once() {
    let r = connected("share");
    r.fake.with(|f| f.add_file("root", "a.txt", "text/plain", b"x"));
    assert!(!r.c.status().share_enabled, "default off");
    let e = r.c.share_ask("a.txt").unwrap_err();
    assert!(e.contains("share-link switch") && e.contains("off"), "{e}");
    r.c.set_switch(SWITCH_SHARE, true).unwrap();
    let (call, words) = r.c.share_ask("a.txt").unwrap();
    assert!(words.contains("anyone") && words.contains("a.txt") && words.contains("can read"), "{words}");
    assert!(r.fake.with(|f| f.permissions.is_empty()), "nothing is shared by the ask");
    assert_eq!(r.c.share_answer(&call, false).unwrap(), None);
    assert!(r.fake.with(|f| f.permissions.is_empty()), "a no shares nothing");
    let (call2, _) = r.c.share_ask("a.txt").unwrap();
    let url = r.c.share_answer(&call2, true).unwrap().unwrap();
    assert!(url.starts_with("https://drive.google.com/file/d/"), "{url}");
    assert_eq!(r.fake.with(|f| f.permissions.clone()), vec![("f1".to_string(), "anyone/reader".to_string())]);
    assert!(r.c.share_answer(&call2, true).is_err(), "a card answers once");
}

#[test]
fn the_space_used_is_said_in_words() {
    let r = connected("quota");
    let s = r.c.status();
    assert_eq!(s.quota, "3 GB of 15 GB used");
}

#[test]
fn a_rate_limit_waits_and_retries_a_full_drive_and_a_missing_file_are_said_in_words() {
    let r = connected("errors");
    r.fake.with(|f| {
        f.add_file("root", "a.txt", "text/plain", b"x");
        f.rate_limit = 2;
    });
    assert_eq!(all_names(&r, ""), ["a.txt"]);
    assert_eq!(*r.sleeps.lock().unwrap(), vec![1000, 2000], "backoff doubles");
    r.fake.with(|f| f.rate_limit = 50);
    let e = r.c.list("").unwrap_err();
    assert!(e.contains("too many requests") && !e.contains('{') && !e.contains("rateLimitExceeded"), "{e}");
    r.fake.with(|f| {
        f.rate_limit = 0;
        f.quota_full = true;
    });
    let e = r.c.write("big.txt", b"x", false).unwrap_err();
    assert!(e.contains("Google Drive is full"), "{e}");
}

#[test]
fn the_read_only_switch_asks_google_for_drive_readonly_and_every_change_is_refused_in_words() {
    let r = rig("readonly");
    r.secrets.set(VAULT_CLIENT_ID, CLIENT_ID).unwrap();
    r.secrets.set(VAULT_CLIENT_SECRET, CLIENT_SECRET).unwrap();
    r.c.set_switch(SWITCH_READONLY, true).unwrap();
    let (addr, card) = r.c.connect_begin().unwrap();
    assert!(card.contains("read") && card.contains("cannot change"), "{card}");
    let (redirect, _) = r.fake.consent(&addr);
    http_get(&redirect);
    assert!(matches!(wait_poll(&r.c), Poll::Done(_)));
    assert_eq!(r.fake.with(|f| f.scope_seen.clone()), vec!["https://www.googleapis.com/auth/drive.readonly".to_string()]);
    for e in [r.c.write("x.txt", b"x", false), r.c.make_dir("d"), r.c.delete("x")] {
        assert!(e.unwrap_err().contains("read only"), "refused before any call");
    }
    assert!(r.fake.with(|f| !f.log.iter().any(|l| l.starts_with("POST /upload") || l.starts_with("PATCH"))));
}

#[test]
fn no_token_and_no_client_secret_is_ever_written_outside_the_vault_after_a_full_run() {
    let r = connected("grep");
    r.fake.with(|f| f.add_file("root", "a.txt", "text/plain", b"x"));
    r.c.list("").unwrap();
    r.c.write("b.txt", b"y", false).unwrap();
    r.c.set_switch(SWITCH_SHARE, true).unwrap();
    r.clock.fetch_add(4000, Ordering::SeqCst);
    r.c.list("").unwrap();
    let mut n = 0;
    let mut stack = vec![r.dir.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            n += 1;
            let text = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned();
            for needle in ["at-1", "at-2", "rt-1", CLIENT_SECRET] {
                assert!(!text.contains(needle), "{needle} found in {}", p.display());
            }
        }
    }
    assert!(n >= 1, "the state file exists, so the scan looked at something");
}
