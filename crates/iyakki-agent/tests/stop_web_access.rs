//! Remote access Stop (KI-3964, D-RA-STOP) over a real `Services` and fake listeners. Own test binary: the door registry is process-wide.
//! A computer WITH a screen: Stop closes every listener the switch does not own. WITHOUT a screen: Stop asks first (the error `STOP_NEEDS_CARD`), changes nothing
//! on a No, closes on a Yes.
use iyakki_agent::webaccess as wa;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Off;
impl iyakki_proxy::Upstream for Off {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn services(tag: &str) -> (Arc<iyakki_agent::services::Services>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("iyakki-stopweb-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (iyakki_agent::services::Services::open(&dir, Arc::new(Off), Arc::new(Off)).unwrap(), dir)
}

fn door(port: u16, closes: &Arc<AtomicUsize>) {
    let c = closes.clone();
    wa::register_boot_door(port, Box::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    }));
}

#[test]
fn stop_follows_the_screen_decision_in_order() {
    let (svc, dir) = services("flow");
    let closes = Arc::new(AtomicUsize::new(0));
    // headless (no probe yet): nothing listens at all, so Stop has nothing to ask about
    assert_eq!(svc.stop_web_access(false), Ok(vec![]));
    // headless, only the switch's own listener: the question too (it is the only way in)
    svc.set_web_access(true).unwrap();
    assert_eq!(svc.stop_web_access(false), Err(wa::STOP_NEEDS_CARD.to_string()));
    assert!(svc.web_access_on(), "No changes nothing");
    assert_eq!(svc.stop_web_access(true), Ok(vec![]));
    assert!(!svc.web_access_on(), "the switch is off after a Stop");
    // headless with a boot door: the question first
    door(8443, &closes);
    svc.set_web_access(true).unwrap();
    assert_eq!(svc.stop_web_access(false), Err(wa::STOP_NEEDS_CARD.to_string()));
    assert!(svc.web_access_on() && closes.load(Ordering::SeqCst) == 0 && wa::boot_port() == Some(8443), "No changes nothing");
    assert!(wa::read_status(&dir).listening, "the page keeps saying what listens");
    // Yes
    assert_eq!(svc.stop_web_access(true), Ok(vec![8443]));
    assert!(!svc.web_access_on() && closes.load(Ordering::SeqCst) == 1 && wa::boot_port().is_none());
    let st = wa::read_status(&dir);
    assert!(!st.listening && st.boot_closed && st.line(false).contains("stays closed until the next start"), "{st:?}");
    // a computer with a screen: no question, every door closed (the boot one and the adopt one)
    wa::set_screen_probe(Box::new(|| true));
    door(8443, &closes);
    door(9443, &closes);
    svc.set_web_access(true).unwrap();
    assert_eq!(svc.stop_web_access(false), Ok(vec![8443, 9443]));
    assert_eq!(closes.load(Ordering::SeqCst), 3);
    assert!(wa::boot_ports().is_empty() && !svc.web_access_on());
    let _ = std::fs::remove_dir_all(&dir);
}
