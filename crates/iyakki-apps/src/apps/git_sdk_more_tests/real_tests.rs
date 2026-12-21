//! Test 70, lane w2-1 (2026-12-16), F-SDK-9975a and F-SDK-9975c: the README pictures of a repository read through the REAL HTTP client of the core (`NetGit`, real TCP on the loopback
//! of this machine), the real vault token of the person's connection, a real PNG and the real decoder, on the port's own thread. The git host on the other end of the socket is a stand-in written
//! here (there is no Gitea on the test machine). Not covered: a real Gitea, a real README on a screen, https.
//! To remove: delete this file and its `mod real;` line (the file is named *_tests.rs so the UI ratchets read it as test code; the module path stays `real`).

use super::*;
use std::io::{Read, Write};

type Seen = Arc<std::sync::Mutex<Vec<(String, String)>>>;

/// A Gitea look-alike: `contents` answers with base64 for known files and 404 for the rest. Every request is kept as (request line, authorization header).
fn loopback_gitea(files: Vec<(String, Vec<u8>)>) -> (u16, Seen) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    crate::tab::spawn(move || {
        for mut c in l.incoming().flatten() {
            let (files, s3) = (files.clone(), s2.clone());
            crate::tab::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = text.lines().next().unwrap_or("").to_string();
                let auth = text.lines().find_map(|l| l.to_ascii_lowercase().starts_with("authorization:").then(|| l.to_string())).unwrap_or_default();
                s3.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((line.clone(), auth));
                let path = line.split(' ').nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
                let (status, body) = match files.iter().find(|(p, _)| path == format!("/api/v1/repos/ops/infra/contents/{p}")) {
                    Some((_, bytes)) => ("200 OK", json!({"type": "file", "encoding": "base64", "size": bytes.len(), "content": iyakki_shared::story::base64_encode(bytes)}).to_string()),
                    None => ("404 Not Found", r#"{"message":"not found"}"#.to_string()),
                };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (port, seen)
}

#[test]
fn a_readme_picture_is_read_through_the_real_http_client_decoded_on_a_thread_and_the_token_is_only_in_the_header() {
    let mut pm = tiny_skia::Pixmap::new(7, 3).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(200, 30, 60, 255));
    let png = pm.encode_png().unwrap();
    let (port, seen) = loopback_gitea(vec![("docs/img/a.png".into(), png), ("docs/img/text.png".into(), b"this is not a picture".to_vec())]);
    let cx = cx_with_clones("git-sdk-real-readme");
    let mut p = CoreGitPort::with_parts(&cx, runner(), Arc::new(iyakki_agent::gitnet::NetGit::default()));
    let conns = iyakki_tile_git::GitPort::conns(&CxPort(&cx));
    let c = conns.add(Connection { name: "Lab".into(), kind: Kind::Gitea, url: format!("http://127.0.0.1:{port}"), account: "amy".into(), ..Default::default() }, Some(TOK)).unwrap();

    // the first ask does not wait for the network; a later ask has the pixels
    assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", "img/a.png").is_none(), "the first ask starts the read and says none");
    let img = until(|| p.readme_picture(&c.id, "ops/infra", "docs/README.md", "img/a.png"));
    assert_eq!((img.width, img.height), (7, 3));
    assert!(img.check().is_ok());
    // a file the host does not have, and bytes that are no picture, give nothing and stop being busy
    for gone in ["img/gone.png", "img/text.png"] {
        assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", gone).is_none());
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if p.readme_picture_busy(gone) { Err("still reading".to_string()) } else { Ok(()) });
        assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", gone).is_none(), "{gone}");
    }
    // what the host heard: only its own API, with the vault's token as the header; the token is in no audit line
    let seen = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    assert!(seen.iter().any(|(l, _)| l.starts_with("GET /api/v1/repos/ops/infra/contents/docs/img/a.png")), "{seen:?}");
    assert!(seen.iter().all(|(l, a)| l.contains("/api/v1/") && a.contains(TOK)), "{seen:?}");
    let log = audit_of(&cx).join("\n");
    assert!(log.contains("git.readme.picture Lab ops/infra docs/img/a.png") && !log.contains(TOK), "{log}");
    // an address that leaves the repository never reaches the socket
    let before = seen.len();
    for web in ["https://example.org/x.png", "../../../etc/passwd"] {
        assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", web).is_none(), "{web}");
    }
    assert_eq!(before, seen.len());
}
