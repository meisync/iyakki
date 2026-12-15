//! The source bundle of a fleet job (F-FLEET-18, 31; D-FLEET-5): a one-shot server the init container fetches it from, over loopback sockets.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::*;

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A plain HTTP/1.0 GET; the status line and the body.
fn get(port: u16, path: &str) -> (String, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // one write: the server's read sees the whole head at once, whatever the load
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let at = out.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(out.len());
    (String::from_utf8_lossy(&out[..at]).lines().next().unwrap_or("").to_string(), out[at..].to_vec())
}

fn split_head(out: &[u8]) -> (String, Vec<u8>) {
    let at = out.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(out.len());
    (String::from_utf8_lossy(&out[..at]).lines().next().unwrap_or("").to_string(), out[at..].to_vec())
}

/// After the one serving, a second asker gets no bytes: the connection is refused, reset, closed unanswered, or answered with a 404.
fn assert_nothing_more_is_served(port: u16, token: &str) {
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    // the server may have closed its listener between the connect and this write: a refused or reset write is the same answer
    let _ = s.write_all(format!("GET /b/{token} HTTP/1.0\r\nHost: x\r\n\r\n").as_bytes());
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    // judged by the bytes, not by the status: once the server has ended, another test's own server may be listening on the freed port
    let (_, body) = split_head(&out);
    assert!(!body.windows(5).any(|w| w == b"PACK."), "the bundle was served twice");
}

#[test]
fn the_bundle_is_served_once_to_a_token_however_the_second_asker_is_timed_even_with_many_servers_running_at_once() {
    // busy threads make the host as loaded as a whole test run does, so a thread is often stopped between two steps of another
    let stop = Arc::new(AtomicBool::new(false));
    let spinners: Vec<_> = (0..16)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || while !stop.load(Ordering::Relaxed) { std::hint::spin_loop() })
        })
        .collect();
    let threads: Vec<_> = (0..32)
        .map(|_| {
            std::thread::spawn(|| {
                for _ in 0..100 {
                    let bytes = b"# v2 git bundle\nPACK....".to_vec();
                    let srv = BundleServer::serve("127.0.0.1:0", bytes.clone(), &sha(&bytes), Duration::from_secs(30)).unwrap();
                    let port = srv.port();
                    let (status, body) = get(port, &format!("/b/{}", srv.token()));
                    assert!(status.contains("200") && body == bytes, "{status}");
                    assert_nothing_more_is_served(port, srv.token());
                    assert!(srv.finished_within(Duration::from_secs(20)));
                }
            })
        })
        .collect();
    let results: Vec<_> = threads.into_iter().map(|t| t.join()).collect();
    stop.store(true, Ordering::Relaxed);
    for s in spinners {
        let _ = s.join();
    }
    assert!(results.iter().all(|r| r.is_ok()), "a round failed");
}

#[test]
fn the_bundle_is_served_once_to_the_one_token_and_only_when_it_is_the_bundle_the_item_names() {
    let bytes = b"# v2 git bundle\nPACK....".to_vec();
    let srv = BundleServer::serve("127.0.0.1:0", bytes.clone(), &sha(&bytes), Duration::from_secs(30)).unwrap();
    let port = srv.port();
    assert!(srv.token().len() == 32 && srv.token().chars().all(|c| c.is_ascii_hexdigit()), "a token of 128 random bits");
    // another token, another path and another method get nothing
    assert!(get(port, "/b/00000000000000000000000000000000").0.contains("404"));
    assert!(get(port, "/").0.contains("404"));
    // the token's own request gets the bytes
    let (status, body) = get(port, &format!("/b/{}", srv.token()));
    assert!(status.contains("200") && body == bytes, "{status}");
    // and only once: the second asker gets nothing, and the server is done
    assert_nothing_more_is_served(port, srv.token());
    assert!(srv.finished_within(Duration::from_secs(5)), "the server ends after it served");
}

#[test]
fn a_bundle_whose_digest_is_not_the_one_promised_is_refused_before_anything_listens() {
    let e = BundleServer::serve("127.0.0.1:0", b"other bytes".to_vec(), &sha(b"the bundle"), Duration::from_secs(30)).err().unwrap();
    assert!(e.contains("digest"), "{e}");
    let e = BundleServer::serve("127.0.0.1:0", vec![], &sha(b""), Duration::from_secs(30)).err().unwrap();
    assert!(e.contains("empty"), "{e}");
    let e = BundleServer::serve("127.0.0.1:0", b"x".to_vec(), "not-a-digest", Duration::from_secs(30)).err().unwrap();
    assert!(e.contains("digest"), "{e}");
}

#[test]
fn a_server_nobody_asks_ends_with_its_time_and_stop_ends_it_at_once() {
    let b = b"bundle".to_vec();
    let quick = BundleServer::serve("127.0.0.1:0", b.clone(), &sha(&b), Duration::from_millis(200)).unwrap();
    assert!(quick.finished_within(Duration::from_secs(5)), "its time ran out");
    let long = BundleServer::serve("127.0.0.1:0", b.clone(), &sha(&b), Duration::from_secs(600)).unwrap();
    let port = long.port();
    long.stop();
    assert!(long.finished_within(Duration::from_secs(5)));
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "nothing listens after stop");
}

#[test]
fn the_fetch_arguments_pass_the_address_and_digest_as_words_never_as_a_shell_line_to_fill_in() {
    let a = fetch_args("http://10.0.0.5:7700/b/abc", &"ab".repeat(32));
    assert_eq!(a[0], "sh");
    assert_eq!(a[1], "-c");
    assert!(!a[2].contains("10.0.0.5") && !a[2].contains(&"ab".repeat(32)), "the script holds no value: {}", a[2]);
    assert!(a[2].contains("sha256sum -c") && a[2].contains("git clone"));
    assert_eq!(&a[4..], ["http://10.0.0.5:7700/b/abc".to_string(), "ab".repeat(32)]);
}

#[test]
fn another_servers_answer_on_the_freed_port_is_not_taken_for_the_bundle_being_served_twice() {
    let bytes = b"# v2 git bundle\nPACK....".to_vec();
    let srv = BundleServer::serve("127.0.0.1:0", bytes.clone(), &sha(&bytes), Duration::from_secs(30)).unwrap();
    let port = srv.port();
    assert!(get(port, &format!("/b/{}", srv.token())).0.contains("200"));
    assert!(srv.finished_within(Duration::from_secs(5)));
    // what a whole test run does by chance: another test's own server gets the port this one freed, and answers 200 to anyone
    let other = std::net::TcpListener::bind(("127.0.0.1", port)).expect("the freed port can be taken again");
    let t = std::thread::spawn(move || {
        if let Ok((mut c, _)) = other.accept() {
            let mut b = [0u8; 256];
            let _ = c.read(&mut b);
            let _ = c.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nhello");
        }
    });
    assert_nothing_more_is_served(port, srv.token());
    let _ = t.join();
}
