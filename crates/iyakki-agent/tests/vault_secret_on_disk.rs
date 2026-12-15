//! F-VAULT-05 on real files: the secret a person types into the private form goes into their vault FILE encrypted. A real `Services` over a real
//! temporary folder, the real vault code (Argon2, ChaCha20-Poly1305) and the real file system; only the network upstream is a stub that is never asked.
//! The test looks at the bytes on disk, restarts the services over the same folder, and tries a wrong password and another person.
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

struct Off;
impl iyakki_proxy::Upstream for Off {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn open(dir: &Path) -> Arc<iyakki_agent::services::Services> {
    iyakki_agent::services::Services::open(dir, Arc::new(Off), Arc::new(Off)).unwrap()
}

fn every_file(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            every_file(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn a_secret_typed_into_the_form_is_encrypted_on_disk_survives_a_restart_and_opens_only_with_the_password() {
    let dir = std::env::temp_dir().join(format!("iyakki-vault05-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let value = "S3cr3t-Value-Zq8-must-not-reach-the-disk";
    {
        let svc = open(&dir);
        svc.on_login("alice", "alice-password-1", false);
        svc.on_login("bob", "bob-password-1", false);
        let id = svc.secret_requests.create("alice", "svc.nas", "NAS login", "password", 1).unwrap();
        assert_eq!(svc.answer_secret_request("alice", &id, "svc.nas", value).unwrap(), "svc.nas");
        assert_eq!(svc.user_get("alice", "svc.nas").unwrap().as_str(), value);
        // another person's vault knows nothing of it
        assert!(svc.user_get("bob", "svc.nas").is_err());
    }
    // on disk: the person's vault file is private and neither the value nor its name is readable anywhere under the data folder
    let vault = dir.join("vault/users/alice.afv");
    assert_eq!(std::fs::metadata(&vault).unwrap().permissions().mode() & 0o777, 0o600);
    let mut files = vec![];
    every_file(&dir, &mut files);
    assert!(files.iter().any(|f| f.ends_with("alice.afv")));
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        assert!(!contains(&bytes, value.as_bytes()), "the value is in {}", f.display());
    }
    let alice = std::fs::read(&vault).unwrap();
    assert!(!contains(&alice, b"svc.nas"), "even the entry name is sealed in the vault file");
    // a restart over the same folder: a wrong password opens nothing, the right one brings the value back
    let svc = open(&dir);
    svc.on_login("alice", "not-the-password", false);
    assert!(svc.user_get("alice", "svc.nas").is_err(), "a wrong password must not open the vault");
    let svc = open(&dir);
    svc.on_login("alice", "alice-password-1", false);
    assert_eq!(svc.user_get("alice", "svc.nas").unwrap().as_str(), value);
    let _ = std::fs::remove_dir_all(&dir);
}
