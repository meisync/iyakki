//! D-RA-STOP: the first-run adopt page holds the web port until the first administrator exists, and closes only on an explicit Stop (a registered boot door).
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A port the testkit reserved until now: the adopt page binds by number, so the number is let go right before it starts.
fn free_port() -> u16 {
    iyakki_testkit::port().release()
}

fn connects(port: u16) -> bool {
    TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_millis(500)).is_ok()
}

#[test]
fn the_adopt_page_stays_open_until_stop_and_stop_closes_it_without_starting_the_sign_in_page() {
    let dir = std::env::temp_dir().join(format!("iyakki-adopt-door-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let adopted = Arc::new(AtomicBool::new(false));
    let a = adopted.clone();
    iyakki_remote::adopt_server::start(dir.clone(), port, Box::new(move || a.store(true, Ordering::SeqCst))).expect("the adopt page starts");
    assert_eq!(iyakki_shared::webaccess::boot_ports(), vec![port], "the adopt listener is a door Stop can close");
    std::thread::sleep(Duration::from_millis(600));
    assert!(connects(port), "the adopt page answers while no administrator exists");
    assert!(connects(port), "and keeps answering (nothing closed it)");
    assert_eq!(iyakki_shared::webaccess::close_boot_doors(), vec![port]);
    let t = Instant::now();
    while connects(port) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!connects(port), "Stop closed the adopt page");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!adopted.load(Ordering::SeqCst), "a Stop is not an adoption: the sign-in page is not started");
    let _ = std::fs::remove_dir_all(&dir);
}
