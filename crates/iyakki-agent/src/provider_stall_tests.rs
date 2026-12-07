//! A model server that accepts the connection and never answers (2026-12-05, QEMU runs 4 and 6): the provider test and the one-turn chat that
//! Settings, Models asks over the UI socket must answer in words within the bound, short of the time the screen program waits for any call, so
//! the core's serving loop for that connection is never held by a provider.

use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use iyakki_proxy::Upstream;

use crate::providers::{Kind, ProviderCfg};
use crate::services::Services;

/// A loopback server that accepts every connection and keeps it open without a word. The sockets are kept alive until the process ends.
fn stalled_server() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for s in l.incoming().flatten() {
            held.push(s);
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn services(tag: &str, url: &str) -> Arc<Services> {
    let d = std::env::temp_dir().join(format!("iyakki-provstall-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // the real timeouts of the core (iyakki-core svc.rs): 10 s quick, 300 s slow
    let quick: Arc<dyn Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(10)));
    let slow: Arc<dyn Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(300)));
    let svc = Services::open(&d, quick, slow).unwrap();
    let mut p = ProviderCfg::new("stuck", Kind::Compat);
    p.base_url = Some(url.to_string());
    svc.settings.lock().unwrap().upsert_provider(p).unwrap();
    svc
}

/// The screen program waits 5 s for any call (`Connection::unix(.., 5 s)`): the answer has to be there before. The core's own bound is the number that
/// decides it, so the test compares the two numbers and never reads a stopwatch (a loaded machine stretches wall time, not the bound).
const SCREEN_WAITS: Duration = Duration::from_secs(5);
const _: () = assert!(crate::facets_g::PROVIDER_CALL_BOUND.as_secs() < SCREEN_WAITS.as_secs(), "the bound of a provider call is short of what the screen waits");

/// Runs `f` on a thread and waits for its answer: a call that never ends fails the test after the testkit's budget instead of hanging it.
fn answers<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let slot: Arc<std::sync::Mutex<Option<T>>> = Arc::default();
    let put = slot.clone();
    std::thread::spawn(move || {
        let v = f();
        *put.lock().unwrap() = Some(v);
    });
    iyakki_testkit::wait::wait_for_state(iyakki_testkit::wait::BUDGET, || slot.lock().unwrap().take().ok_or_else(|| "the call has not answered".to_string()))
}

#[test]
fn the_provider_test_of_a_server_that_never_answers_ends_in_words_before_the_screen_gives_up() {
    let svc = services("test", &stalled_server());
    let ai = svc.ai();
    let a2 = ai.clone();
    let e = answers(move || a2.provider_test("stuck")).unwrap_err();
    assert!(e.contains("did not answer in") && e.contains("seconds"), "{e}");
    // and the next provider call is not held by the one that stalled
    assert!(answers(move || ai.provider_check("stuck")).is_ok());
}

#[test]
fn the_one_turn_chat_of_a_server_that_never_answers_ends_in_words_before_the_screen_gives_up() {
    let svc = services("chat", &stalled_server());
    let ai = svc.ai();
    let e = answers(move || ai.provider_chat("stuck", "any", &[iyakki_shared::chat::Message::user("hi")])).unwrap_err();
    assert!(e.contains("did not answer in") && e.contains("seconds"), "{e}");
}
