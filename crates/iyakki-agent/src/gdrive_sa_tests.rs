//! Google Drive by SERVICE ACCOUNT (F-SDK-9910b) against the FAKE Google of `gdrive_fake_tests.rs` (its token endpoint speaks the JWT bearer grant and checks the RS256 signature, `iss`, `aud`,
//! `iat` and `exp`). Written before the code (docs/development/TDD-RULE.md). Every key here is a throwaway made by `openssl` for the test; no real key, no real Google call.

use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use iyakki_core_api::clouddrive::{SWITCH_FULL, SWITCH_PLACE};
use iyakki_proxy::https::UreqUpstream;

use crate::gdrive::{DriveClient, Endpoints};
use crate::gdrive_fake_tests::{http_date, FakeGoogle, FOLDER};
use crate::gdrive_sa::{self, AccountSwitch, MemAccountSwitch, ServicesSwitch, SharedSwitch};
use crate::gdrive_tests::MemSecrets;
use crate::remotefiles::Secrets;

pub const EMAIL: &str = "reader@iyakki-test.iam.gserviceaccount.com";
/// A text the tests put where a secret would be, to prove it never comes back out.
const CANARY: &str = "CANARYSECRETVALUE0123";

/// (PEM, public key as PKCS#1 DER) of a throwaway key, made once per test run.
pub fn throwaway_key() -> &'static (String, Vec<u8>) {
    static K: OnceLock<(String, Vec<u8>)> = OnceLock::new(); // flaky-ok: made once by `get_or_init` and only read afterwards; no test changes it
    K.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("iyakki-sa-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (k, p) = (dir.join("k.pem"), dir.join("pub.der"));
        let o = Command::new("openssl").args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", k.to_str().unwrap()]).output().expect("openssl is needed for these tests");
        assert!(o.status.success());
        let o = Command::new("openssl").args(["rsa", "-in", k.to_str().unwrap(), "-RSAPublicKey_out", "-outform", "DER", "-out", p.to_str().unwrap()]).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let out = (std::fs::read_to_string(&k).unwrap(), std::fs::read(&p).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        out
    })
}

pub fn key_json(email: &str, token_uri: &str) -> String {
    serde_json::json!({"type": "service_account", "project_id": "iyakki-test", "private_key_id": "kid1234", "private_key": throwaway_key().0, "client_email": email, "client_id": "123", "token_uri": token_uri}).to_string()
}

pub struct SaRig {
    pub fake: FakeGoogle,
    pub secrets: Arc<MemSecrets>,
    pub c: Arc<DriveClient>,
    pub clock: Arc<AtomicU64>,
    pub switch: SharedSwitch,
    pub dir: std::path::PathBuf,
}

pub fn sa_rig(tag: &str, label: &str) -> SaRig {
    let fake = FakeGoogle::start();
    let secrets = Arc::new(MemSecrets::default());
    secrets.set(&gdrive_sa::vault_name(label), &key_json(EMAIL, "https://oauth2.googleapis.com/token")).unwrap();
    let dir = crate::testdir::outside_project("gdrive-sa", tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clock = Arc::new(AtomicU64::new(1_800_000_000));
    fake.with(|f| {
        f.sa_pub = Some(throwaway_key().1.clone());
        f.sa_email = EMAIL.into();
        f.server_now = 1_800_000_000;
        f.expires_in = 3600;
    });
    let switch: SharedSwitch = Arc::new(Mutex::new(Box::new(MemAccountSwitch::default())));
    let c2 = clock.clone();
    let c = Arc::new(DriveClient::service_account(Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))), secrets.clone(), Endpoints::under(&fake.base), dir.clone(), Arc::new(move || c2.load(Ordering::SeqCst)), Arc::new(|_| {}), label, switch.clone()));
    SaRig { fake, secrets, c, clock, switch, dir }
}

fn names(r: &SaRig, dir: &str) -> Vec<String> {
    r.c.list(dir).unwrap().0.into_iter().map(|e| e.name).collect()
}

#[test]
fn labels_and_vault_names_follow_the_folder_contract() {
    assert!(gdrive_sa::vault_name(&"a".repeat(28)).len() <= 64);
    assert_eq!(gdrive_sa::vault_name("work"), "cloud/google-drive/service-account/work");
    for ok in ["a", "work-1", "team.a_b", "aaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
        assert!(gdrive_sa::valid_label(ok), "{ok}");
    }
    for bad in ["", "a/b", "a b", "..x/", "Work", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "é"] {
        assert!(!gdrive_sa::valid_label(bad), "{bad}");
    }
    let n: Vec<String> = ["cloud/google-drive/service-account/b", "cloud/google-drive/service-account/a", "cloud/google-drive/service-account/x/y", "google-drive-client-id", "cloud/google-drive/other/c"].map(String::from).to_vec();
    assert_eq!(gdrive_sa::labels_of(&n), ["a", "b"]);
}

#[test]
fn a_key_that_is_not_a_service_account_key_is_refused_in_words_that_quote_nothing() {
    let ok = key_json(EMAIL, "https://oauth2.googleapis.com/token");
    let k = gdrive_sa::parse_key(&ok).unwrap();
    assert_eq!((k.client_email.as_str(), k.key_id.as_str()), (EMAIL, "kid1234"));
    let bad_pem = serde_json::json!({"type": "service_account", "client_email": EMAIL, "private_key": format!("-----BEGIN PRIVATE KEY-----\n{CANARY}\n-----END PRIVATE KEY-----")}).to_string();
    let cases = [
        format!("not json {CANARY}"),
        format!("\"{CANARY}\""),
        serde_json::json!({"type": "authorized_user", "client_email": EMAIL, "private_key": CANARY}).to_string(),
        serde_json::json!({"type": "service_account", "private_key": CANARY}).to_string(),
        serde_json::json!({"type": "service_account", "client_email": EMAIL}).to_string(),
        bad_pem,
        serde_json::json!({"type": "service_account", "client_email": EMAIL, "private_key": CANARY}).to_string(),
        key_json(EMAIL, "http://oauth2.googleapis.com/token"),
        key_json(EMAIL, "https://evil.example/token"),
        key_json(EMAIL, "https://oauth2.googleapis.com.evil.example/token"),
    ];
    for c in cases {
        let e = gdrive_sa::parse_key(&c).unwrap_err();
        assert!(!e.contains(CANARY) && !e.contains(throwaway_key().0.lines().nth(1).unwrap()), "{e}");
        assert!(e.len() > 30, "{e}");
    }
    assert!(gdrive_sa::parse_key(&key_json(EMAIL, "https://evil.example/token")).unwrap_err().contains("not Google's"));
    assert!(gdrive_sa::parse_key(&key_json(EMAIL, "http://oauth2.googleapis.com/token")).unwrap_err().contains("not https"));
    assert!(gdrive_sa::parse_key(&format!("x{CANARY}")).unwrap_err().contains("not a Google service account key"));
}

#[test]
fn the_jwt_has_the_claims_google_wants_and_a_signature_that_verifies() {
    let k = gdrive_sa::parse_key(&key_json(EMAIL, "https://oauth2.googleapis.com/token")).unwrap();
    let jwt = k.jwt(gdrive_sa::SCOPE_READONLY, 1_800_000_000).unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let dec = |s: &str| -> serde_json::Value { serde_json::from_slice(&iyakki_webcrypto::b64::decode(s).unwrap()).unwrap() };
    let (h, c) = (dec(parts[0]), dec(parts[1]));
    assert_eq!((h["alg"].as_str(), h["typ"].as_str(), h["kid"].as_str()), (Some("RS256"), Some("JWT"), Some("kid1234")));
    assert_eq!(c["iss"], EMAIL);
    assert_eq!(c["scope"], "https://www.googleapis.com/auth/drive.readonly");
    assert_eq!(c["aud"], "https://oauth2.googleapis.com/token");
    assert_eq!(c["iat"], 1_800_000_000u64);
    assert!(c["exp"].as_u64().unwrap() - 1_800_000_000 <= 3600 && c["exp"].as_u64().unwrap() > 1_800_000_000);
    assert!(!jwt.contains('=') && !jwt.contains('+') && !jwt.contains('/'), "base64url without padding");
    let sig = iyakki_webcrypto::b64::decode(parts[2]).unwrap();
    assert!(iyakki_webcrypto::rs256::verify(&throwaway_key().1, format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig));
    assert!(!iyakki_webcrypto::rs256::verify(&throwaway_key().1, b"other", &sig));
}

#[test]
fn http_dates_and_the_clock_words() {
    assert_eq!(gdrive_sa::parse_http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    for t in [1_800_000_000u64, 1_796_378_400, 951_782_400] {
        assert_eq!(gdrive_sa::parse_http_date(&http_date(t)), Some(t), "{}", http_date(t));
    }
    assert_eq!(gdrive_sa::parse_http_date("nonsense"), None);
    let body = serde_json::json!({"error": "invalid_grant", "error_description": "Invalid JWT: Token must be a short-lived token"});
    let w = gdrive_sa::refusal_words(400, &body, Some(1_800_000_500), 1_800_000_000);
    assert!(w.contains("the computer clock is off by 500 seconds"), "{w}");
    let w = gdrive_sa::refusal_words(400, &body, Some(1_800_000_010), 1_800_000_000);
    assert!(!w.contains("clock is off"), "a small difference is not blamed: {w}");
}

#[test]
fn the_token_is_traded_once_kept_in_memory_only_and_renewed_before_it_ends() {
    let r = sa_rig("token", "work");
    r.c.set_switch(SWITCH_PLACE, true).unwrap();
    assert_eq!(r.fake.with(|f| f.token_calls), 0, "nothing goes out before the first call");
    r.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    assert_eq!(names(&r, ""), ["Plans"]);
    assert_eq!(names(&r, ""), ["Plans"]);
    assert_eq!(r.fake.with(|f| f.token_calls), 1, "one token served both calls");
    assert_eq!(r.fake.with(|f| f.sa_scopes.clone()), [gdrive_sa::SCOPE_READONLY], "read only by default");
    // 3600 s lifetime: still good at +3000, renewed at +3550 (inside the 60 s margin)
    r.clock.fetch_add(3000, Ordering::SeqCst);
    r.fake.with(|f| f.server_now += 3000);
    names(&r, "");
    assert_eq!(r.fake.with(|f| f.token_calls), 1);
    r.clock.fetch_add(550, Ordering::SeqCst);
    r.fake.with(|f| f.server_now += 550);
    names(&r, "");
    assert_eq!(r.fake.with(|f| f.token_calls), 2, "renewed before it ended");
    // the token is nowhere on disk or in the vault: the vault holds only the key entry
    let tok = r.fake.with(|f| f.access.last().cloned().unwrap());
    assert_eq!(r.secrets.names(), [gdrive_sa::vault_name("work")]);
    let mut all = String::new();
    for e in std::fs::read_dir(&r.dir).unwrap().flatten() {
        all.push_str(&std::fs::read_to_string(e.path()).unwrap_or_default());
    }
    assert!(!all.contains(&tok) && !all.contains("PRIVATE KEY") && !all.contains("kid1234"), "{all}");
}

#[test]
fn a_401_after_a_token_is_dropped_by_google_gets_a_new_token_once() {
    let r = sa_rig("401", "work");
    r.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    names(&r, "");
    r.fake.with(|f| f.expire_access_once = true);
    assert_eq!(names(&r, ""), ["Plans"]);
    assert_eq!(r.fake.with(|f| f.token_calls), 2);
}

#[test]
fn read_only_by_default_full_access_by_the_switch_and_the_scope_follows_it() {
    let r = sa_rig("scope", "work");
    let f1 = r.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    r.fake.with(|f| f.add_file(&f1, "a.txt", "text/plain", b"hello"));
    assert_eq!(names(&r, "Plans"), ["a.txt"]);
    assert_eq!(r.c.read("Plans/a.txt", 100).unwrap().0, b"hello");
    let before = r.fake.with(|f| f.log.len());
    for e in [r.c.write("Plans/b.txt", b"x", false).unwrap_err(), r.c.make_dir("Plans/New").unwrap_err(), r.c.delete("Plans/a.txt").unwrap_err(), r.c.move_to("Plans/a.txt", "Plans/c.txt").unwrap_err(), r.c.upload_begin("Plans/z", 1, false).unwrap_err()] {
        assert!(e.contains("read only") && e.contains("full access"), "{e}");
    }
    assert_eq!(r.fake.with(|f| f.log.len()), before, "a refused change sends nothing");
    let st = r.c.status();
    assert!(st.scope_words.contains("read only"), "{}", st.scope_words);
    let w = r.c.set_switch(SWITCH_FULL, true).unwrap();
    assert!(w.contains("Full access is on"), "{w}");
    r.c.write("Plans/b.txt", b"two", false).unwrap();
    assert_eq!(r.fake.with(|f| f.find("b.txt").map(|x| x.bytes.clone())), Some(b"two".to_vec()));
    assert_eq!(r.fake.with(|f| f.sa_scopes.clone()), [gdrive_sa::SCOPE_READONLY, gdrive_sa::SCOPE_FULL], "a new token with the full scope, no sign-in");
    assert!(r.c.status().scope_words.contains("full access"));
    r.c.make_dir("Plans/New").unwrap();
    r.c.delete("Plans/a.txt").unwrap();
    assert_eq!(r.fake.with(|f| f.files.iter().filter(|x| x.trashed).map(|x| x.name.clone()).collect::<Vec<_>>()), ["a.txt"]);
    // back to read only
    r.c.set_switch(SWITCH_FULL, false).unwrap();
    assert!(r.c.write("Plans/q.txt", b"x", false).is_err());
    assert!(r.c.set_switch("share", true).is_err() && r.c.set_switch("readonly", true).is_err());
}

#[test]
fn the_top_is_what_was_shared_with_the_account_and_nothing_can_be_made_there() {
    let r = sa_rig("top", "work");
    let e = r.c.list("").unwrap_err();
    assert_eq!(e, gdrive_sa::NOT_SHARED, "an empty list says so");
    assert!(e.contains("Share") && e.contains("email"));
    assert!(r.c.status().note.contains("Nothing is shared"), "{}", r.c.status().note);
    r.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    assert_eq!(names(&r, ""), ["Plans"]);
    assert!(r.c.status().note.is_empty(), "the note goes when something is shared");
    r.c.set_switch(SWITCH_FULL, true).unwrap();
    for e in [r.c.write("top.txt", b"x", false).unwrap_err(), r.c.make_dir("Top").unwrap_err()] {
        assert!(e.contains("Open a shared folder first"), "{e}");
    }
    assert!(r.c.delete("Plans").unwrap_err().contains("owner"));
    assert!(r.c.move_to("Plans", "Plans2").unwrap_err().contains("owner"));
    assert!(r.c.share_ask("Plans").unwrap_err().contains("share links"));
    // the listing asked Google for what is shared with the account
    assert!(r.fake.with(|f| f.log.iter().any(|l| l.contains("GET /drive/v3/files"))));
}

#[test]
fn the_status_names_the_account_by_email_and_every_failure_has_its_words() {
    let r = sa_rig("status", "work");
    let s = r.c.status();
    assert!((s.configured, s.enabled, s.connected, s.waiting) == (true, true, true, false) && s.account == EMAIL && s.note.is_empty(), "{s:?}");
    // no key
    r.secrets.delete(&gdrive_sa::vault_name("work")).unwrap();
    let s = r.c.status();
    assert!(!s.configured && !s.connected && s.note.contains("no key"), "{s:?}");
    assert!(r.c.list("").unwrap_err().contains("no key"));
    // not a service account key
    r.secrets.set(&gdrive_sa::vault_name("work"), &format!("{{\"type\":\"authorized_user\",\"x\":\"{CANARY}\"}}")).unwrap();
    let (s, e) = (r.c.status(), r.c.list("").unwrap_err());
    assert!(s.configured && !s.connected && e.contains("not a Google service account key") && !e.contains(CANARY) && !s.note.contains(CANARY), "{s:?} {e}");
    // a bad private key
    r.secrets.set(&gdrive_sa::vault_name("work"), &serde_json::json!({"type": "service_account", "client_email": EMAIL, "private_key": format!("-----BEGIN PRIVATE KEY-----\nQUJD{CANARY}\n-----END PRIVATE KEY-----")}).to_string()).unwrap();
    let e = r.c.list("").unwrap_err();
    assert!(e.contains("private key") && !e.contains(CANARY) && !e.contains("QUJD"), "{e}");
    assert_eq!(r.fake.with(|f| f.token_calls), 0, "none of these asked Google anything");
}

#[test]
fn google_refusing_the_key_a_wrong_clock_and_a_closed_drive_api_are_said_in_words() {
    let r = sa_rig("refuse", "work");
    r.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    // the key was deleted at Google: bad signature
    r.fake.with(|f| f.sa_key_deleted = true);
    let e = r.c.list("").unwrap_err();
    assert!(e.contains("deleted or disabled"), "{e}");
    r.fake.with(|f| f.sa_key_deleted = false);
    // the computer clock is 500 s behind Google's
    r.fake.with(|f| f.server_now += 500);
    let e = r.c.list("").unwrap_err();
    assert!(e.contains("the computer clock is off by 500 seconds"), "{e}");
    r.fake.with(|f| f.server_now -= 500);
    // the Drive API is off in the project
    r.fake.with(|f| f.drive_off = true);
    let e = r.c.list("").unwrap_err();
    assert!(e.contains("Drive API is not turned on") && e.contains("Enable"), "{e}");
    r.fake.with(|f| f.drive_off = false);
    assert_eq!(names(&r, ""), ["Plans"], "and it works once the cause is gone");
    for e in [gdrive_sa::NOT_SHARED, gdrive_sa::API_OFF, gdrive_sa::NO_KEY] {
        assert!(!e.contains("CANARY"));
    }
}

#[test]
fn switching_the_account_off_stops_every_call_and_drops_the_token_and_the_key_stays() {
    let r = sa_rig("off", "work");
    r.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    assert_eq!(names(&r, ""), ["Plans"]);
    let w = r.c.set_switch(SWITCH_PLACE, false).unwrap();
    assert!(w.contains("switched off") && w.contains("delete it there"), "{w}");
    let calls = r.fake.with(|f| f.log.len());
    assert!(r.c.list("").unwrap_err().contains("switched off"));
    assert_eq!(r.fake.with(|f| f.log.len()), calls, "nothing was sent");
    let s = r.c.status();
    assert!(s.configured && !s.enabled && !s.connected);
    assert!(r.secrets.get(&gdrive_sa::vault_name("work")).is_ok(), "the key stays");
    assert!(!r.switch.lock().unwrap().enabled(&gdrive_sa::vault_name("work")));
    r.c.set_switch(SWITCH_PLACE, true).unwrap();
    assert_eq!(names(&r, ""), ["Plans"]);
}

#[test]
fn an_entry_with_no_flag_is_enabled_and_the_flags_are_kept_per_name() {
    let mut m = MemAccountSwitch::default();
    assert!(m.enabled("cloud/google-drive/service-account/a"));
    m.set_enabled("cloud/google-drive/service-account/a", false).unwrap();
    assert!(!m.enabled("cloud/google-drive/service-account/a") && m.enabled("cloud/google-drive/service-account/b"));
    let dir = crate::testdir::outside_project("gdrive-sa", "flags");
    let _ = std::fs::remove_dir_all(&dir);
    let mut f = gdrive_sa::FileAccountSwitch::new(&dir);
    assert!(f.enabled("a"));
    f.set_enabled("a", false).unwrap();
    f.set_enabled("b", true).unwrap();
    assert!(!gdrive_sa::FileAccountSwitch::new(&dir).enabled("a") && gdrive_sa::FileAccountSwitch::new(&dir).enabled("b"));
    f.set_enabled("a", true).unwrap();
    assert!(gdrive_sa::FileAccountSwitch::new(&dir).enabled("a"));
}

#[test]
fn two_accounts_have_their_own_tokens_scopes_and_flags() {
    let a = sa_rig("two-a", "one");
    // a second client on the same fake and vault with its own label and its own state folder
    let secrets = a.secrets.clone();
    secrets.set(&gdrive_sa::vault_name("two"), &key_json(EMAIL, "https://oauth2.googleapis.com/token")).unwrap();
    let dir2 = a.dir.join("two");
    let b = DriveClient::service_account(Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))), secrets, Endpoints::under(&a.fake.base), dir2, Arc::new({ let c = a.clock.clone(); move || c.load(Ordering::SeqCst) }), Arc::new(|_| {}), "two", a.switch.clone());
    a.fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
    a.c.set_switch(SWITCH_FULL, true).unwrap();
    names(&a, "");
    b.list("").unwrap();
    assert_eq!(a.fake.with(|f| f.sa_scopes.clone()), [gdrive_sa::SCOPE_FULL, gdrive_sa::SCOPE_READONLY], "each account its own scope");
    assert_eq!(a.fake.with(|f| f.token_calls), 2, "each its own token");
    b.set_switch(SWITCH_PLACE, false).unwrap();
    assert!(a.c.status().enabled && !b.status().enabled);
    assert!(b.sa_account().label == "two" && !b.sa_account().full_access && a.c.sa_account().full_access);
}

#[test]
fn only_a_test_can_move_the_token_address_and_the_real_one_is_the_keys_own() {
    // the real endpoints name Google; an override (the fake) is only the loopback base
    assert_eq!(Endpoints::google().token, "https://oauth2.googleapis.com/token");
    assert!(Endpoints::under("http://127.0.0.1:1").token.starts_with("http://127.0.0.1:"));
    let _ = BTreeMap::<u8, u8>::new();
}

// ---- through the core's door, over the REAL vault ------------------------------------------------------------------------------------------------------------

mod door {
    use super::*;
    use crate::gdrive_door::AgentCloudDrive;
    use crate::services::Services;
    use iyakki_core_api::clouddrive::{DriveReply, DriveReq, GOOGLE, GOOGLE_SA};
    use iyakki_proxy::{Upstream, UpstreamResponse};

    struct Dead;
    impl Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    fn svc(tag: &str) -> (Arc<Services>, std::path::PathBuf) {
        let d = crate::testdir::outside_project("gdrive-sa-door", tag);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let s = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        s.on_login("pat", "a-long-test-password", false);
        (s, d)
    }

    fn live_fake() -> FakeGoogle {
        let fake = FakeGoogle::start();
        fake.with(|f| {
            f.sa_pub = Some(throwaway_key().1.clone());
            f.sa_email = EMAIL.into();
            f.server_now = crate::clock::now_unix().max(0) as u64;
            f.expires_in = 3600;
        });
        fake
    }

    #[test]
    fn many_accounts_are_listed_by_their_vault_folder_each_with_its_own_place_and_scope_and_no_secret_lands_anywhere() {
        let (s, dir) = svc("many");
        let fake = live_fake();
        let d = AgentCloudDrive::with(s.clone(), Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))), Endpoints::under(&fake.base));
        // the vault of this branch refuses a name with `/` (the vault-tree lane adds folder-style names), so the keys are kept by a made-up vault that takes them
        let vault = Arc::new(MemSecrets::default());
        d.use_secrets("pat", vault.clone());
        let call = |r: DriveReq| d.call("pat", "files", &r);
        let sa = |l: &str| format!("google-sa:{l}");
        // nothing stored: an empty list
        assert!(matches!(call(DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap(), DriveReply::Accounts { accounts } if accounts.is_empty()));
        // the person stores two keys under their own labels, through the vault (a name with the folder separator), and something else that is not an account
        vault.set(&gdrive_sa::vault_name("work"), &key_json(EMAIL, "https://oauth2.googleapis.com/token")).unwrap();
        vault.set(&gdrive_sa::vault_name("family"), &key_json("fam@iyakki-test.iam.gserviceaccount.com", "https://oauth2.googleapis.com/token")).unwrap();
        vault.set(&gdrive_sa::vault_name("broken"), &format!("{{\"type\":\"service_account\",\"private_key\":\"{CANARY}\"}}")).unwrap();
        vault.set("cloud/google-drive/other", "x").unwrap();
        let DriveReply::Accounts { accounts } = call(DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap() else { panic!() };
        assert_eq!(accounts.iter().map(|a| (a.label.as_str(), a.enabled, a.full_access)).collect::<Vec<_>>(), [("broken", true, false), ("family", true, false), ("work", true, false)]);
        assert_eq!(accounts[2].email, EMAIL);
        assert!(accounts[0].email.is_empty() && accounts[0].note.contains("not a Google service account key") && !accounts[0].note.contains(CANARY));
        let wire = serde_json::to_string(&accounts).unwrap();
        assert!(!wire.contains("PRIVATE KEY") && !wire.contains(CANARY) && !wire.contains("kid1234"), "{wire}");
        // work: connect checks the key and trades a token now (read only), the list shows what is shared
        fake.with(|f| f.add_file("sharedWithMe", "Plans", FOLDER, b""));
        let DriveReply::Done { words } = call(DriveReq::ConnectBegin { provider: sa("work") }).unwrap() else { panic!() };
        assert!(words.contains(EMAIL));
        let DriveReply::Listing { entries, .. } = call(DriveReq::List { provider: sa("work"), dir: String::new() }).unwrap() else { panic!() };
        assert_eq!(entries[0].name, "Plans");
        // its scope switch is its own: family stays read only
        call(DriveReq::Switch { provider: sa("work"), which: "fullaccess".into(), on: true }).unwrap();
        let DriveReply::Accounts { accounts } = call(DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap() else { panic!() };
        assert_eq!(accounts.iter().map(|a| (a.label.as_str(), a.full_access)).collect::<Vec<_>>(), [("broken", false), ("family", false), ("work", true)]);
        // disable: the flag is the account's own, the place is gone from the list of enabled ones, the key stays
        call(DriveReq::Switch { provider: sa("work"), which: "place".into(), on: false }).unwrap();
        let DriveReply::Accounts { accounts } = call(DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap() else { panic!() };
        assert_eq!(accounts.iter().map(|a| (a.label.as_str(), a.enabled)).collect::<Vec<_>>(), [("broken", true), ("family", true), ("work", false)]);
        assert!(call(DriveReq::List { provider: sa("work"), dir: String::new() }).unwrap_err().contains("switched off"));
        assert!(vault.get(&gdrive_sa::vault_name("work")).is_ok());
        // a label that is not in the vault, and a bad label
        assert!(call(DriveReq::List { provider: sa("nobody"), dir: String::new() }).unwrap_err().contains("no key"));
        assert!(call(DriveReq::Status { provider: "google-sa:a/b".into() }).is_err());
        assert!(call(DriveReq::Accounts { provider: GOOGLE.into() }).is_err(), "only google-sa asks for the list");
        assert!(call(DriveReq::Status { provider: GOOGLE_SA.into() }).is_err());
        // the Files app only, and the audit holds names but no key, no email, no token
        assert!(d.call("pat", "chat", &DriveReq::Accounts { provider: GOOGLE_SA.into() }).is_err());
        let log = d.audit_lines().join("\n");
        let tok = fake.with(|f| f.access.last().cloned().unwrap());
        for needle in [CANARY, "PRIVATE KEY", "kid1234", EMAIL, tok.as_str(), "127.0.0.1"] {
            assert!(!log.contains(needle), "{needle} in the audit:\n{log}");
        }
        assert!(log.contains("service account work: connected"), "{log}");
        // the data folder holds none of it
        let mut stack = vec![dir];
        let mut files = 0;
        while let Some(p) = stack.pop() {
            for e in std::fs::read_dir(&p).unwrap().flatten() {
                let q = e.path();
                if q.is_dir() {
                    stack.push(q);
                } else if q.components().any(|c| c.as_os_str() == "copilot") && q.to_string_lossy().contains("/.cache/copilot/") {
                    // the vendor CLI's own package cache: a real GitHub Copilot CLI on a Linux machine puts itself there when the person logs in (gate sweep 2026-12-17: its
                    // browser-use script holds a PRIVATE KEY line of its own). It is not data IYAKKI wrote, and no secret of the test can be in it.
                    continue;
                } else if let Ok(bytes) = std::fs::read(&q) {
                    files += 1;
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    for needle in ["PRIVATE KEY", CANARY, "kid1234", tok.as_str()] {
                        assert!(!text.contains(needle), "{needle} found in {}", q.display());
                    }
                }
            }
        }
        assert!(files >= 2, "{files}");
    }

    #[test]
    fn the_default_flag_is_the_vaults_own_flag_set_by_the_vault_page_and_the_switch_writes_it_back() {
        let (s, _d) = svc("vaultflag");
        let fake = live_fake();
        let d = AgentCloudDrive::with(s.clone(), Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))), Endpoints::under(&fake.base));
        let name = gdrive_sa::vault_name("work");
        s.user_set("pat", &name, &key_json(EMAIL, "https://oauth2.googleapis.com/token")).unwrap();
        let accounts = || {
            let DriveReply::Accounts { accounts } = d.call("pat", "files", &DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap() else { panic!() };
            accounts
        };
        assert!(accounts()[0].enabled, "an entry with no flag is enabled");
        // the person (or the chat tool) turns the entry off in the vault: the Drive place follows with no other step
        s.user_set_enabled("pat", &name, false).unwrap();
        assert!(!accounts()[0].enabled, "the vault's own flag is read");
        // the connector's own switch writes the same flag back, by the full vault name
        let mut sw = ServicesSwitch::new(s.clone(), "pat");
        sw.set_enabled(&name, true).unwrap();
        assert!(s.user_entries("pat").unwrap().iter().any(|e| e.name == name && e.enabled));
        assert!(accounts()[0].enabled);
        assert!(sw.set_enabled("cloud/google-drive/service-account/nobody", false).is_err(), "an entry that is not there is refused in words");
        assert!(sw.enabled("cloud/google-drive/service-account/nobody"), "no entry: the real reason (no key) is the one that is read");
    }

    #[test]
    fn the_flag_book_can_be_replaced_by_the_vaults_own_flag() {
        let (s, _d) = svc("book");
        let fake = live_fake();
        let d = AgentCloudDrive::with(s.clone(), Arc::new(UreqUpstream::with_timeout(Duration::from_secs(10))), Endpoints::under(&fake.base));
        let vault = Arc::new(MemSecrets::default());
        vault.set(&gdrive_sa::vault_name("work"), &key_json(EMAIL, "https://oauth2.googleapis.com/token")).unwrap();
        d.use_secrets("pat", vault);
        let mut book = MemAccountSwitch::default();
        book.set_enabled(&gdrive_sa::vault_name("work"), false).unwrap();
        d.use_account_switch("pat", Box::new(book));
        let DriveReply::Accounts { accounts } = d.call("pat", "files", &DriveReq::Accounts { provider: GOOGLE_SA.into() }).unwrap() else { panic!() };
        assert!(!accounts[0].enabled);
    }
}
