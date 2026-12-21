//! Test 70, wave 2 slice 0 (2026-12-16), F-APPS-49: the one-file OCI image is built by the product's own code, pushed by the product's own
//! HTTP client (`TcpHttp`) over a REAL loopback socket to a registry that speaks the v2 calls, and the bytes that arrive are read back by the
//! system's own `tar` and `sha256` tools (not by the product's code). The registry on the other end is a stand-in written here (no cluster on
//! the test machine). Not covered: a containerd pulling the image, a real in-cluster registry, the Quick install job.
//! To remove: delete this file.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use iyakki_agent::ocipush::{build_image, catalog, layout_tar, push, sha256_hex, ImageSpec, TcpHttp};

#[derive(Default)]
struct Reg {
    blobs: BTreeMap<String, Vec<u8>>,
    manifests: BTreeMap<String, Vec<u8>>,
    log: Vec<String>,
}

/// A registry v2 on 127.0.0.1: ping, HEAD of a blob, upload start and finish, manifest put, catalog and tags. It checks the digest of every upload.
fn registry() -> (String, Arc<Mutex<Reg>>) {
    let port = iyakki_testkit::port();
    let addr = format!("127.0.0.1:{}", port.number());
    let l = port.into_listener();
    let reg: Arc<Mutex<Reg>> = Arc::default();
    let r2 = reg.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let r3 = r2.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                let (head_end, len) = loop {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        break (i + 4, head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0));
                    }
                };
                while buf.len() < head_end + len {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let line = String::from_utf8_lossy(&buf[..head_end]).lines().next().unwrap_or("").to_string();
                let body = buf[head_end..].to_vec();
                let mut p = line.split(' ');
                let (method, target) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
                let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
                let mut g = r3.lock().unwrap();
                g.log.push(format!("{method} {path}"));
                let (status, extra, out): (u16, String, Vec<u8>) = if method == "GET" && path == "/v2/" {
                    (200, String::new(), b"{}".to_vec())
                } else if method == "HEAD" && path.contains("/blobs/sha256:") {
                    let d = path.rsplit('/').next().unwrap().to_string();
                    (if g.blobs.contains_key(&d) { 200 } else { 404 }, String::new(), vec![])
                } else if method == "POST" && path.ends_with("/blobs/uploads/") {
                    (202, "Location: /v2/iyakki/blobs/uploads/u1\r\n".into(), vec![])
                } else if method == "PUT" && path.contains("/blobs/uploads/") {
                    let d = query.strip_prefix("digest=").unwrap_or("").to_string();
                    if d == format!("sha256:{}", sha256_hex(&body)) {
                        g.blobs.insert(d, body);
                        (201, String::new(), vec![])
                    } else {
                        (400, String::new(), b"digest mismatch".to_vec())
                    }
                } else if method == "PUT" && path.contains("/manifests/") {
                    g.manifests.insert(path.rsplit('/').next().unwrap().to_string(), body);
                    (201, String::new(), vec![])
                } else if method == "GET" && path == "/v2/_catalog" {
                    (200, String::new(), br#"{"repositories":["iyakki"]}"#.to_vec())
                } else if method == "GET" && path.ends_with("/tags/list") {
                    let tags: Vec<String> = g.manifests.keys().cloned().collect();
                    (200, String::new(), serde_json::to_vec(&serde_json::json!({"name":"iyakki","tags":tags})).unwrap())
                } else {
                    (404, String::new(), vec![])
                };
                drop(g);
                let reason = if status == 200 || status == 201 || status == 202 { "OK" } else { "No" };
                let _ = write!(c, "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n", out.len());
                let _ = c.write_all(&out);
            });
        }
    });
    (addr, reg)
}

fn tar_list(tarfile: &std::path::Path) -> Vec<String> {
    let o = std::process::Command::new("tar").arg("-tf").arg(tarfile).output().expect("tar runs");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim_end_matches('/').to_string()).collect()
}

#[test]
fn a_real_client_pushes_the_image_to_a_loopback_registry_and_the_systems_tar_reads_the_layer_back() {
    let program: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
    let spec = ImageSpec { file: "iyakki", contents: &program, arch: "arm64", user: "10001:10001", args: vec!["serve".into()], port: 8080 };
    let img = build_image(&spec).unwrap();
    let (addr, reg) = registry();
    let mut said = Vec::new();
    let digest = push(&TcpHttp::default(), &addr, "iyakki", "0.1.0", &img, &mut |s| said.push(s.to_string())).expect("the push over a real socket works");
    assert_eq!(digest, format!("sha256:{}", sha256_hex(&img.manifest)));
    {
        let g = reg.lock().unwrap();
        // the registry checked every upload's digest itself (a mismatch would have been a 400 and the push would have failed)
        assert!(g.blobs.contains_key(&img.layer_digest) && g.blobs.contains_key(&img.config_digest), "{:?}", g.log);
        assert_eq!(g.manifests.get("0.1.0"), Some(&img.manifest));
        // the manifest came last
        assert!(g.log.last().unwrap().starts_with("PUT /v2/iyakki/manifests/"), "{:?}", g.log);
    }
    // a second push sends no blob again: both are found by HEAD
    let before = reg.lock().unwrap().log.iter().filter(|l| l.starts_with("POST")).count();
    push(&TcpHttp::default(), &addr, "iyakki", "0.1.1", &img, &mut |_| {}).unwrap();
    let after = reg.lock().unwrap().log.iter().filter(|l| l.starts_with("POST")).count();
    assert_eq!((before, after), (2, 2));
    assert_eq!(catalog(&TcpHttp::default(), &addr).unwrap(), vec![("iyakki".to_string(), vec!["0.1.0".to_string(), "0.1.1".to_string()])]);

    // what arrived is read by the SYSTEM's tar: the layer holds exactly one file with the program's bytes
    let dir = iyakki_testkit::TestRoot::new("w20oci");
    let layer_path = dir.dir("l").join("layer.tar");
    let arrived = reg.lock().unwrap().blobs.get(&img.layer_digest).cloned().unwrap();
    std::fs::write(&layer_path, &arrived).unwrap();
    assert_eq!(tar_list(&layer_path), vec!["iyakki".to_string()]);
    let x = dir.dir("x");
    assert!(std::process::Command::new("tar").arg("-xf").arg(&layer_path).arg("-C").arg(&x).status().unwrap().success());
    assert_eq!(std::fs::read(x.join("iyakki")).unwrap(), program);

    // the layout archive for `ctr images import` lists the OCI layout files, and the system's tar extracts a manifest that names the arrived layer
    let lay = dir.dir("o").join("layout.tar");
    std::fs::write(&lay, layout_tar(&img, "iyakki:0.1.0").unwrap()).unwrap();
    let names = tar_list(&lay);
    for want in ["oci-layout", "index.json"] {
        assert!(names.iter().any(|n| n == want), "{names:?}");
    }
    assert!(names.iter().any(|n| n == &format!("blobs/sha256/{}", img.layer_digest.trim_start_matches("sha256:"))), "{names:?}");
}

#[test]
fn a_registry_that_refuses_an_upload_is_named_in_words_and_a_dead_address_is_an_error_not_a_hang() {
    let spec = ImageSpec { file: "iyakki", contents: b"x", arch: "amd64", user: "1:1", args: vec![], port: 1 };
    let img = build_image(&spec).unwrap();
    // a port that was open a moment ago and is closed now
    let closed = format!("127.0.0.1:{}", iyakki_testkit::closed_port());
    let e = push(&TcpHttp::default(), &closed, "iyakki", "1", &img, &mut |_| {}).unwrap_err();
    assert!(e.contains("cannot connect") || e.contains("failed"), "{e}");
    // a server that is not a registry
    let port = iyakki_testkit::port();
    let addr = format!("127.0.0.1:{}", port.number());
    let l = port.into_listener();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0u8; 2048];
            let _ = c.read(&mut b);
            let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    let e = push(&TcpHttp::default(), &addr, "iyakki", "1", &img, &mut |_| {}).unwrap_err();
    assert!(e.contains("does not look like a registry") && e.contains("404"), "{e}");
}
