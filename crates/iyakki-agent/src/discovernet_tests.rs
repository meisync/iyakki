use super::discovernet::*;
use iyakki_mobile_proto::discover::{self, Answer, DiscoverError, Found, Network, ScanReport};
use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const FP: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn answer(fp: &str) -> Answer {
    Answer { product: "IYAKKI".into(), version: "0.1.0".into(), name: "Desk".into(), fingerprint: fp.into(), clients: true }
}

/// A stream that records what was written and answers with canned bytes.
struct Duplex {
    wrote: Vec<u8>,
    reply: std::io::Cursor<Vec<u8>>,
}
impl Read for Duplex {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.reply.read(b)
    }
}
impl Write for Duplex {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.wrote.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_look_sends_exactly_the_one_plain_request_and_reads_the_answer_body() {
    let body = format!(r#"{{"product":"IYAKKI","version":"1","name":"Desk","fingerprint":"{FP}","clients":true}}"#);
    let http = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let mut d = Duplex { wrote: vec![], reply: std::io::Cursor::new(http.into_bytes()) };
    let got = exchange(&mut d, "10.8.0.2:8443", Instant::now() + Duration::from_secs(2)).unwrap();
    assert_eq!(String::from_utf8(d.wrote).unwrap(), discover::request("10.8.0.2:8443"), "nothing but the plain request is sent: no cookie, no credential, no body");
    let b = body_of_200(&got).unwrap();
    assert_eq!(discover::parse_answer(b).unwrap().name, "Desk");
    // a computer that answers 404 (clients off in an old release, a gate with nothing to say) or something else is not a hit
    assert!(body_of_200(b"HTTP/1.1 404 Not Found\r\n\r\nnope").is_none());
    assert!(body_of_200(b"garbage").is_none());
    // an empty reply or a closed stream is no answer
    let mut e = Duplex { wrote: vec![], reply: std::io::Cursor::new(vec![]) };
    assert!(exchange(&mut e, "10.8.0.2:8443", Instant::now() + Duration::from_secs(1)).is_none());
}

#[test]
fn an_answer_that_does_not_name_the_certificate_that_was_shown_is_dropped() {
    assert!(names_the_shown_certificate(&answer(FP), &FP.to_uppercase().as_bytes().chunks(2).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(":")));
    assert!(names_the_shown_certificate(&answer(FP), FP));
    let other = "f".repeat(64);
    assert!(!names_the_shown_certificate(&answer(FP), &other), "a computer cannot claim another one's fingerprint");
    assert!(!names_the_shown_certificate(&answer(FP), ""));
}

#[test]
fn typed_ranges_are_read_strictly_and_a_public_one_is_refused_before_any_look() {
    assert_eq!(ranges_from(Some("10.8.0.0/24, 192.168.1.0/24")).unwrap().len(), 2);
    assert!(ranges_from(Some("10.8.0.0/24,nonsense")).is_err());
    struct Never;
    impl Network for Never {
        fn probe(&self, _: Ipv4Addr, _: u16, _: u64) -> Option<Answer> {
            panic!("a refused range must not be looked at");
        }
    }
    let public = ranges_from(Some("8.8.8.0/24")).unwrap();
    assert_eq!(run_scan(&Never, &public, None, &AtomicBool::new(false)).unwrap_err(), discover::DiscoverError::NotPrivate);
}

#[test]
fn the_port_set_is_the_default_and_the_one_given_once() {
    struct Ports(std::sync::Mutex<Vec<u16>>);
    impl Network for Ports {
        fn probe(&self, _: Ipv4Addr, p: u16, _: u64) -> Option<Answer> {
            let mut v = self.0.lock().unwrap();
            if !v.contains(&p) {
                v.push(p);
            }
            None
        }
    }
    let n = Ports(Default::default());
    let r = ranges_from(Some("192.168.1.5/32")).unwrap();
    run_scan(&n, &r, Some(9443), &AtomicBool::new(false)).unwrap();
    let mut got = n.0.lock().unwrap().clone();
    got.sort_unstable();
    assert_eq!(got, [8443, 9443]);
    let n2 = Ports(Default::default());
    run_scan(&n2, &r, Some(8443), &AtomicBool::new(false)).unwrap();
    assert_eq!(n2.0.lock().unwrap().len(), 1, "the default port is not asked twice");
}

#[test]
fn the_report_names_what_was_found_and_says_that_looking_is_not_pairing() {
    let none = ScanReport { found: vec![], probed: 254, cancelled: false };
    assert_eq!(report_lines(&none).len(), 1);
    assert!(report_lines(&none)[0].starts_with("None found"));
    let one = ScanReport { found: vec![Found { addr: "10.8.0.2:8443".into(), answer: answer(FP) }], probed: 254, cancelled: false };
    let lines = report_lines(&one).join("\n");
    assert!(lines.contains("Found 1 computer") && lines.contains("Desk") && lines.contains("10.8.0.2:8443") && lines.contains("01:23:45:67:89:ab"), "{lines}");
    assert!(lines.contains("not pairing") && lines.contains("iyakki dev pair"), "{lines}");
    assert!(!lines.contains(FP), "only the short fingerprint is printed in the text report");
    let j: serde_json::Value = serde_json::from_str(&report_json(&one)).unwrap();
    assert_eq!((j["found"][0]["address"].as_str(), j["found"][0]["fingerprint"].as_str(), j["probed"].as_u64()), (Some("10.8.0.2:8443"), Some(FP), Some(254)));
}

fn ip(s: &str) -> Ipv4Addr {
    s.parse().unwrap()
}

fn cli(args: &[&str]) -> (Result<(), String>, Vec<String>) {
    let a: Vec<String> = std::iter::once("discover").chain(args.iter().copied()).map(String::from).collect();
    let mut lines = Vec::new();
    let r = crate::devmode::cli::run(&a, &mut |s| lines.push(s.to_string()));
    (r, lines)
}

#[test]
fn the_cli_refuses_a_public_or_bad_range_and_a_bad_port_before_it_looks_at_anything() {
    let (r, lines) = cli(&["--subnet", "8.8.8.0/24"]);
    assert!(r.unwrap_err().contains("Only private networks"), "never the internet");
    assert!(lines.is_empty());
    assert!(cli(&["--subnet", "nonsense"]).0.unwrap_err().contains("network range"));
    assert!(cli(&["--subnet", "10.0.0.0/16"]).0.unwrap_err().contains("too many"));
    assert!(cli(&["--subnet", "192.168.1.5/32", "--port", "0"]).0.unwrap_err().contains("port"));
    assert!(cli(&["--subnet", "192.168.1.5/32", "--port", "x"]).0.unwrap_err().contains("port"));
}

#[test]
fn the_cli_help_lists_discover_and_says_it_is_read_only() {
    let u = crate::devmode::cli::usage();
    assert!(u.contains("discover [--from") && u.contains("read-only"), "{u}");
}

#[test]
fn the_plan_defaults_to_one_24_of_a_saved_computer_then_this_computers_own_and_follows_from_to_or_a_subnet() {
    let own = [ip("192.168.68.64")];
    // a saved computer comes first, this computer's own address is left out of the hosts
    let p = plan(None, None, None, &[ip("10.8.0.9")], &own).unwrap();
    assert!(p.words.contains("10.8.0.2 to 10.8.0.254") && p.words.contains("saved computer"), "{}", p.words);
    assert_eq!((p.hosts.len(), p.hosts[0]), (253, ip("10.8.0.2")));
    // nothing saved: this computer's own /24, and its own address is not looked at
    let q = plan(None, None, None, &[], &own).unwrap();
    assert_eq!((q.hosts.len(), q.hosts[0], *q.hosts.last().unwrap()), (252, ip("192.168.68.2"), ip("192.168.68.254")));
    assert!(!q.hosts.contains(&own[0]) && q.words.starts_with("Looking at 192.168.68.2 to 192.168.68.254"));
    // From and To win, and follow the rules
    let r = plan(None, Some("192.168.68.10"), Some("192.168.68.20"), &[ip("10.8.0.9")], &own).unwrap();
    assert_eq!(r.hosts.len(), 11);
    assert_eq!(plan(None, Some("192.168.68.20"), Some("192.168.68.10"), &[], &own).unwrap_err(), DiscoverError::BadRange);
    assert_eq!(plan(None, Some("8.8.8.1"), Some("8.8.8.9"), &[], &own).unwrap_err(), DiscoverError::NotPrivate);
    assert_eq!(plan(None, Some("10.0.0.1"), Some("10.0.4.1"), &[], &own).unwrap_err(), DiscoverError::TooBig);
    assert_eq!(plan(None, Some("10.0.0.1"), None, &[], &own).unwrap_err(), DiscoverError::BadRange, "one of the two is not enough");
    // --subnet as before
    let s = plan(Some("10.8.0.0/24"), None, None, &[], &own).unwrap();
    assert_eq!(s.hosts.len(), 254);
    assert_eq!(plan(Some("8.8.8.0/24"), None, None, &[], &own).unwrap_err(), DiscoverError::NotPrivate);
    // no address anywhere and nothing typed
    assert_eq!(plan(None, None, None, &[], &[]).unwrap_err(), DiscoverError::Nothing);
}

#[test]
fn the_cli_takes_from_and_to() {
    assert!(cli(&["--from", "8.8.8.1", "--to", "8.8.8.9"]).0.unwrap_err().contains("Only private networks"));
    assert!(cli(&["--from", "10.0.0.9", "--to", "10.0.0.1"]).0.unwrap_err().contains("network range"));
    assert!(crate::devmode::cli::usage().contains("--from"));
}
