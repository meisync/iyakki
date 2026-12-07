//! What the radio tests of the shell need from the real services: the radio player with a fake streamer, the account's station files, a server whose
//! certificate chain is incomplete. F-SDK-8702: the older RADIO tile (`iyakki-tile-radio`) is deleted; the screen tests are the SDK app's (`radio_sdk.rs`
//! and the crate `iyakki-app-radio`).

use super::AppCx;
use iyakki_agent::facets_h::RealServices as _;
use iyakki_agent::radio::StationStore;
use iyakki_proxy::certinfo;
use iyakki_proxy::{StreamHead, Streamer};
use iyakki_tile_api::radio::{self, RadioState};
use std::sync::{Arc, Mutex};

use crate::apps::tests::{cx_with_admin_store, services_in, temp_dir};

fn store(cx: &AppCx) -> StationStore {
    StationStore::new(cx.data_dir(), &cx.session.user)
}

/// Silence in MP3 frames that never ends (a little slower than real time, so the test stays quiet).
struct Endless(Vec<u8>, usize);
impl std::io::Read for Endless {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        std::thread::sleep(std::time::Duration::from_millis(2)); // flaky-ok: paces a fake endless stream so it is not read in a hot loop; no test waits on it
        let n = out.len().min(417);
        for b in out[..n].iter_mut() {
            *b = self.0[self.1 % self.0.len()];
            self.1 += 1;
        }
        Ok(n)
    }
}

pub(crate) struct Fake(pub(crate) Mutex<Vec<String>>);
impl Streamer for Fake {
    fn open(&self, url: &str, _h: &[(String, String)]) -> Result<StreamHead, String> {
        self.0.lock().unwrap().push(url.to_string());
        let mut frame = vec![0u8; 417];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
        Ok(StreamHead { status: 200, headers: vec![("content-type".into(), "audio/mpeg".into())], body: Box::new(Endless(frame, 0)) })
    }
}

pub(crate) fn cx(tag: &str) -> (AppCx, Arc<Fake>) {
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    cx.services = services_in(&d, Arc::new(crate::apps::tests::Offline));
    let f = Arc::new(Fake(Mutex::new(vec![])));
    cx.radio().set_streamer(f.clone());
    cx.radio().set_retry_wait(std::time::Duration::from_millis(20));
    cx.settings().lock().unwrap().update(|s| s.voice.play_cmd = "tee /dev/null".into()).unwrap();
    (cx, f)
}
pub(crate) fn wait(cx: &AppCx, what: impl Fn(&RadioState) -> bool) {
    let __wall = std::time::Instant::now();
    while __wall.elapsed() < std::time::Duration::from_secs(30) {
        if what(&cx.radio().state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{:?}", cx.radio().state());
}


/// A server that sends its leaf only: the usual check fails, the exact certificate approved by a person plays.
pub(crate) struct NoChain(pub(crate) Vec<u8>, pub(crate) Mutex<Vec<String>>);
impl Streamer for NoChain {
    fn open(&self, url: &str, _h: &[(String, String)]) -> Result<StreamHead, String> {
        self.1.lock().unwrap().push(format!("open {url}"));
        Err("io: invalid peer certificate: UnknownIssuer".into())
    }
    fn open_tls(&self, url: &str, h: &[(String, String)], mode: &iyakki_proxy::TlsMode) -> Result<StreamHead, String> {
        self.1.lock().unwrap().push(format!("tls {url}"));
        match mode {
            iyakki_proxy::TlsMode::Pin(fp) if certinfo::norm_fingerprint(fp) == certinfo::norm_fingerprint(&certinfo::fingerprint(&self.0)) => Fake(Mutex::new(vec![])).open(url, h),
            _ => Err("io: invalid peer certificate: UnknownIssuer".into()),
        }
    }
    fn peer_chain(&self, _: &str, _: u16) -> Result<Vec<Vec<u8>>, String> {
        Ok(vec![self.0.clone()])
    }
}

pub(crate) fn chain_world(tag: &str, years: Option<(i32, i32)>) -> (AppCx, Arc<NoChain>, String) {
    let (cx, _) = cx(tag);
    let leaf = iyakki_proxy::testcerts::leaf_der(&["radios.example.org"], years, None);
    let fp = certinfo::fingerprint(&leaf);
    let net = Arc::new(NoChain(leaf, Mutex::new(vec![])));
    cx.radio().set_streamer(net.clone());
    store(&cx).add("Hello FM", "https://radios.example.org:8002/3").unwrap();
    (cx, net, fp)
}

pub(crate) fn pin_of(cx: &AppCx) -> Option<radio::CertPin> {
    store(cx).list().iter().find(|s| s.name == "Hello FM").and_then(|s| s.cert_pin.clone())
}

pub(crate) fn audit_has(cx: &AppCx, what: &str) -> bool {
    cx.audit.recent(50).iter().any(|l| l.contains(what))
}


#[test]
fn the_toolkit_free_fingerprint_helpers_equal_the_proxys() {
    for fp in ["aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99:aa:bb:cc:dd", "0011", "", "zz:XY:12:ab"] {
        assert_eq!(radio::norm_fingerprint(fp), certinfo::norm_fingerprint(fp), "{fp}");
        assert_eq!(radio::fingerprint_groups(fp), certinfo::fingerprint_groups(fp), "{fp}");
        assert_eq!(radio::short_fingerprint(fp), certinfo::short_fingerprint(fp), "{fp}");
    }
    for t in [0i64, 86_400, 1_700_000_000, 4_102_444_800] {
        assert_eq!(iyakki_tile_api::radio::date_text(t), certinfo::date_text(t));
    }
}
