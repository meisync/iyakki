//! F-DEV-25: `iyakki dev ssh`. The system `ssh` is a fake (a closure) that records what it is given; the port probe is real, on a loopback socket.

use std::cell::RefCell;
use std::net::TcpListener;

use super::cli::Args;
use super::cli_ssh::{openssh_identity, run};
use super::client::{Device, Home};
use super::devssh::authorized_line;

fn home(tag: &str) -> (Home, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("iyakki-clissh-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (Home::at(&dir), dir)
}

fn pair(h: &Home, host: &str, account: &str) {
    let d = Device { name: "dev1".into(), host: host.into(), addr: String::new(), port: 7979, fingerprint: "AA:BB".into(), account: account.into(), paired_at: 1, seen_at: 1 };
    std::fs::write(h.dir().join("devices.json"), serde_json::json!({"schema":1,"default":"dev1","devices":[d]}).to_string()).unwrap();
}

fn args(v: &[&str]) -> Args {
    Args::parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
}

fn b64d(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut n = 0;
    for c in s.bytes().filter(|c| *c != b'=') {
        let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|x| *x == c).unwrap() as u32;
        acc = acc << 6 | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
            acc &= (1 << n) - 1;
        }
    }
    out
}

#[test]
fn the_identity_file_is_an_unencrypted_openssh_ed25519_key_of_the_pairing_key() {
    let seed = [7u8; 32];
    let sk = ed25519_dalek::SigningKey::from_bytes(&seed);
    let public = sk.verifying_key().to_bytes();
    let pem = openssh_identity(&seed, &public, "iyakki-dev");
    assert!(pem.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\n") && pem.trim_end().ends_with("-----END OPENSSH PRIVATE KEY-----"), "{pem}");
    assert!(pem.lines().all(|l| l.len() <= 70));
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    let raw = b64d(&body);
    assert!(raw.starts_with(b"openssh-key-v1\0"));
    // the public half in the file is the key the device wrote as the only authorized key
    let hex: String = public.iter().map(|b| format!("{b:02x}")).collect();
    let line = authorized_line(&hex).unwrap();
    let blob = b64d(line.split(' ').nth(1).unwrap());
    assert!(raw.windows(blob.len()).any(|w| w == blob.as_slice()), "the file holds the public key blob the device authorizes");
    // read the fields in order: magic, cipher none, kdf none, kdf options, one key, the public blob, the private part
    let mut at = 15;
    fn string(raw: &[u8], at: &mut usize) -> Vec<u8> {
        let n = u32::from_be_bytes(raw[*at..*at + 4].try_into().unwrap()) as usize;
        *at += 4;
        let v = raw[*at..*at + n].to_vec();
        *at += n;
        v
    }
    assert_eq!(string(&raw, &mut at), b"none");
    assert_eq!(string(&raw, &mut at), b"none");
    assert_eq!(string(&raw, &mut at), b"");
    assert_eq!(&raw[at..at + 4], &1u32.to_be_bytes());
    at += 4;
    assert_eq!(string(&raw, &mut at), blob);
    let private = string(&raw, &mut at);
    assert_eq!(private.len() % 8, 0, "the private part is padded to the cipher block size");
    assert_eq!(private[..4], private[4..8], "the two check numbers are equal");
    assert_eq!(at, raw.len());
}

#[test]
fn it_logs_in_with_the_identity_to_the_paired_address_and_account_and_never_prints_the_key() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    // the real port is 22; the probe is tried against the paired host on port 22, so the test uses the probe override of the host:port form
    let (h, dir) = home("ok");
    pair(&h, "127.0.0.1", "admin");
    let seen: RefCell<Vec<(String, Vec<String>)>> = RefCell::default();
    let mut said = Vec::new();
    let launch = |p: &str, a: &[String]| -> Result<i32, String> {
        seen.borrow_mut().push((p.to_string(), a.to_vec()));
        Ok(0)
    };
    let r = run("ssh", &args(&["ssh", "--home", dir.to_str().unwrap(), "--ssh-port", &l.local_addr().unwrap().port().to_string()]), &h, &launch, &mut |s| said.push(s.to_string())).unwrap();
    assert_eq!(r, Ok(()), "{said:?}");
    let seen = seen.borrow();
    assert_eq!(seen.len(), 1);
    let (prog, a) = &seen[0];
    assert_eq!(prog, "ssh");
    assert!(a.windows(2).any(|w| w[0] == "-i" && w[1].starts_with(dir.to_str().unwrap())), "{a:?}");
    assert!(a.contains(&"IdentitiesOnly=yes".to_string()) && a.contains(&"StrictHostKeyChecking=accept-new".to_string()), "{a:?}");
    assert!(!a.iter().any(|x| x.contains("StrictHostKeyChecking=no")));
    assert_eq!(a.last().unwrap(), "admin@127.0.0.1");
    // the identity is a private file made from this computer's key and is not in the output
    let id = a.windows(2).find(|w| w[0] == "-i").unwrap()[1].clone();
    let text = std::fs::read_to_string(&id).unwrap();
    assert!(text.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&id).unwrap().permissions().mode() & 0o777, 0o600);
    let hex = crate::pkg::signing_key_hex(&h.key().unwrap());
    assert!(said.iter().all(|s| !s.contains(&hex) && !s.contains("PRIVATE KEY")), "{said:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn when_ssh_is_not_open_it_says_so_plainly_and_starts_nothing() {
    let (h, dir) = home("closed");
    pair(&h, "127.0.0.1", "admin");
    // a port nobody listens on
    let free = crate::testdir::free_port();
    let called = RefCell::new(0);
    let launch = |_: &str, _: &[String]| -> Result<i32, String> {
        *called.borrow_mut() += 1;
        Ok(0)
    };
    let r = run("ssh", &args(&["ssh", "--home", dir.to_str().unwrap(), "--ssh-port", &free.to_string()]), &h, &launch, &mut |_| {}).unwrap();
    let e = r.unwrap_err();
    assert!(e.contains("ssh is not open") && e.contains("OS DEV"), "{e}");
    assert_eq!(*called.borrow(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_failing_ssh_exit_code_is_reported_and_a_missing_ssh_program_is_said() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port().to_string();
    let (h, dir) = home("exit");
    pair(&h, "127.0.0.1", "admin");
    let a = args(&["ssh", "--home", dir.to_str().unwrap(), "--ssh-port", &port]);
    let r = run("ssh", &a, &h, &|_: &str, _: &[String]| Ok(255), &mut |_| {}).unwrap();
    assert!(r.unwrap_err().contains("255"));
    let r = run("ssh", &a, &h, &|_: &str, _: &[String]| Err("no ssh program on this computer".into()), &mut |_| {}).unwrap();
    assert!(r.unwrap_err().contains("no ssh program"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn other_words_are_not_this_command() {
    let (h, dir) = home("other");
    assert!(run("info", &args(&["info"]), &h, &|_: &str, _: &[String]| Ok(0), &mut |_| {}).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_real_ssh_keygen_reads_the_identity_and_gives_the_pairing_public_key() {
    let Ok(ver) = std::process::Command::new("ssh-keygen").arg("-?").output() else {
        eprintln!("no ssh-keygen on this computer: the identity file was not read by the real tool here");
        return;
    };
    let _ = ver;
    let (h, dir) = home("keygen");
    let k = h.key().unwrap();
    let public = k.verifying_key().to_bytes();
    let file = dir.join("id_test");
    super::write_private(&file, openssh_identity(&k.to_bytes(), &public, "iyakki-dev").as_bytes()).unwrap();
    let out = std::process::Command::new("ssh-keygen").args(["-y", "-f"]).arg(&file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let hex: String = public.iter().map(|b| format!("{b:02x}")).collect();
    // ssh-keygen adds the comment of the identity file after the key
    let got = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(got.split_whitespace().take(2).collect::<Vec<_>>().join(" "), authorized_line(&hex).unwrap());
    let _ = std::fs::remove_dir_all(dir);
}
