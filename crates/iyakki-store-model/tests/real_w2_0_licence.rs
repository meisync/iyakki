//! Test 70, wave 2 slice 0 (2026-12-16), F-APPSTORE-08: the licence token over a REAL store folder, real ed25519 keys and the real random device id
//! (read from the system's random source), kept across "restarts" (a second `LicenseStore` on the same folder) and edited on disk the way a person
//! could. Not covered: the whole install flow of a paid package (that is `iyakki-agent`'s test), a payment provider (none exists by decision).
//! To remove: delete this file.

use iyakki_store_model::pkg::public_key_hex;
use iyakki_store_model::store_license::{Check, LicenseError, LicenseStore, Token};
use iyakki_store_model::store_revocation::Revocations;
use iyakki_store_model::store_trust::Roots;

const NOW: i64 = 1_800_000_000;

/// A real key from the system's random source (the product's own `new_signing_key` is behind a test feature).
fn new_signing_key() -> Result<ed25519_dalek::SigningKey, String> {
    use std::io::Read;
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(ed25519_dalek::SigningKey::from_bytes(&b))
}

fn folder(tag: &str) -> iyakki_testkit::TestRoot {
    iyakki_testkit::TestRoot::new(&format!("w20lic-{tag}"))
}

#[test]
fn a_licence_kept_in_a_real_folder_survives_a_restart_and_a_byte_changed_on_disk_is_refused() {
    let root = folder("a");
    let d = root.path().to_path_buf();
    let publisher = new_signing_key().unwrap();
    let issuers = vec![public_key_hex(&publisher)];
    let roots = Roots::with("r", &new_signing_key().unwrap());
    let revs = Revocations::default();

    let device = LicenseStore::new(&d).device_id();
    assert_eq!(device.len(), 32);
    let t = Token::issue(&publisher, "pro-editor", "acme", &device, "", "L-1", "standard", NOW - 10, NOW + 1000);
    // the person adds it from a file: the text is read, parsed strictly, checked, then kept
    let file = d.join("from-publisher.json");
    std::fs::write(&file, t.to_json()).unwrap();
    let parsed = Token::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let ok = |tok: &Token, dev: &str, now: i64| tok.verify(&Check { app: "pro-editor", issuers: &issuers, roots: &roots, device: dev, account: "alice", now, revocations: &revs });
    ok(&parsed, &device, NOW).unwrap();
    LicenseStore::new(&d).save(&parsed).unwrap();

    // a "restart": a new store object on the same folder gives the same device and the same token, and it still verifies
    let again = LicenseStore::new(&d);
    assert_eq!(again.device_id(), device);
    let kept = again.get("pro-editor").expect("kept on disk");
    assert_eq!(kept, parsed);
    ok(&kept, &again.device_id(), NOW).unwrap();
    assert_eq!(ok(&kept, &again.device_id(), NOW + 5000), Err(LicenseError::Expired(NOW + 1000)));

    // the person edits the kept file to remove the expiry: the file still parses, the signature no longer fits
    let path = d.join("licenses/pro-editor.json");
    let text = std::fs::read_to_string(&path).unwrap().replace(&format!("\"expires\": {}", NOW + 1000), "\"expires\": 0");
    std::fs::write(&path, &text).unwrap();
    let edited = LicenseStore::new(&d).get("pro-editor").expect("still a token");
    assert_eq!(edited.expires, 0);
    assert_eq!(ok(&edited, &device, NOW + 5000), Err(LicenseError::BadSignature));
    // half a file is not a token at all
    std::fs::write(&path, &text[..text.len() / 2]).unwrap();
    assert!(LicenseStore::new(&d).get("pro-editor").is_none());
}

#[test]
fn another_computers_folder_has_another_device_and_a_licence_copied_over_is_for_the_wrong_device() {
    let (ra, rb) = (folder("b1"), folder("b2"));
    let (a, b) = (ra.path().to_path_buf(), rb.path().to_path_buf());
    let publisher = new_signing_key().unwrap();
    let issuers = vec![public_key_hex(&publisher)];
    let roots = Roots::with("r", &new_signing_key().unwrap());
    let revs = Revocations::default();
    let (da, db) = (LicenseStore::new(&a).device_id(), LicenseStore::new(&b).device_id());
    assert_ne!(da, db, "a random id, not a constant");
    let t = Token::issue(&publisher, "pro-editor", "acme", &da, "", "L-7", "", NOW, 0);
    // copy the kept file to the other folder
    LicenseStore::new(&a).save(&t).unwrap();
    std::fs::create_dir_all(b.join("licenses")).unwrap();
    std::fs::copy(a.join("licenses/pro-editor.json"), b.join("licenses/pro-editor.json")).unwrap();
    let on_b = LicenseStore::new(&b).get("pro-editor").unwrap();
    let r = on_b.verify(&Check { app: "pro-editor", issuers: &issuers, roots: &roots, device: &db, account: "", now: NOW, revocations: &revs });
    assert_eq!(r, Err(LicenseError::WrongDevice));
    // a name that walks out of the folder is no app
    assert!(LicenseStore::new(&b).get("../device-id").is_none());
}
