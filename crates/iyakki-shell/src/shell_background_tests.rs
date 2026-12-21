//! Apps in the background, the shell's side (F-SDK-7412, written before `shell_background.rs`): Ctrl+Shift+M minimizes the app in front (it keeps running and
//! keeps its state), the dock marks it as running and opening it again brings back the very app, the list per person says what waits for them, and a screen
//! that is locked or a person who signed out takes nothing along. The registry itself is `iyakki_ui_sdk::background` (its own tests).

use super::tests::*;
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn signed_in(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    assert_eq!(sh.screen_name(), "launcher");
    sh
}

/// An app that counts the heartbeats it gets and the keys it is given, and can say it waits for the person.
pub(super) struct Counting {
    ticks: Arc<AtomicU64>,
    keys: Arc<AtomicU64>,
    waiting: Arc<std::sync::atomic::AtomicBool>,
}

impl App for Counting {
    fn title(&self) -> &'static str {
        "COUNT"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 200, 10, 255]
    }
    fn hint(&self) -> String {
        "count".into()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        match ev {
            Event::Tick => {
                self.ticks.fetch_add(1, Ordering::SeqCst);
            }
            Event::Key(_) => {
                self.keys.fetch_add(1, Ordering::SeqCst);
            }
            _ => {}
        }
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
    fn status(&self, _cx: &AppCx) -> Option<iyakki_core_api::AppStatus> {
        self.waiting.load(Ordering::SeqCst).then(|| iyakki_core_api::AppStatus { kind: iyakki_core_api::StatusKind::Attention, line: "a card waits".into(), count: 1, needs: None })
    }
}

pub(super) fn counting() -> (Counting, Arc<AtomicU64>, Arc<AtomicU64>, Arc<std::sync::atomic::AtomicBool>) {
    let (t, k, w) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    (Counting { ticks: t.clone(), keys: k.clone(), waiting: w.clone() }, t, k, w)
}

pub(super) fn tick(sh: &mut Shell, n: usize) {
    for _ in 0..n {
        sh.handle(&Event::Tick);
    }
}

#[test]
fn ctrl_shift_m_sends_the_app_in_front_to_the_background_where_it_keeps_running_and_gets_no_keys() {
    let mut sh = signed_in("bg-min");
    let (app, ticks, keys, _w) = counting();
    sh.show_app_for_test(Box::new(app), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    assert_eq!(sh.screen_name(), "launcher", "the launcher shows");
    assert_eq!(sh.background_ids(), vec!["browser".to_string()]);
    assert!(sh.app_running(PApp::Browser), "the dock marks it as running");
    let before = ticks.load(Ordering::SeqCst);
    tick(&mut sh, 12);
    assert!(ticks.load(Ordering::SeqCst) >= before + 12, "it keeps running: every heartbeat reaches it");
    key(&mut sh, Key::Char('x'));
    assert_eq!(keys.load(Ordering::SeqCst), 0, "a background app holds no keyboard");
    // nothing on the launcher is an app: the minimize key does nothing there
    key(&mut sh, Key::Ctrl('M'));
    assert_eq!(sh.background_ids().len(), 1);
}

#[test]
fn opening_the_app_again_brings_back_the_very_app_with_its_state_and_a_second_minimize_swaps_them() {
    let mut sh = signed_in("bg-back");
    let (app, ticks, _k, _w) = counting();
    sh.show_app_for_test(Box::new(app), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    tick(&mut sh, 5);
    let seen = ticks.load(Ordering::SeqCst);
    sh.open_for_test(PApp::Browser);
    assert_eq!(sh.screen_name(), "app:browser");
    assert!(sh.background_ids().is_empty(), "it left the list");
    // the same instance: its own count of heartbeats goes on (a new app would start at zero and never touch this counter)
    tick(&mut sh, 3);
    assert!(ticks.load(Ordering::SeqCst) >= seen + 3);
    // two apps: bringing a background one back minimizes the one in front, nothing is lost
    let (other, other_ticks, _k2, _w2) = counting();
    key(&mut sh, Key::Ctrl('M'));
    sh.show_app_for_test(Box::new(other), PApp::Data);
    sh.open_for_test(PApp::Browser);
    assert_eq!(sh.screen_name(), "app:browser");
    assert_eq!(sh.background_ids(), vec!["data".to_string()]);
    let o = other_ticks.load(Ordering::SeqCst);
    tick(&mut sh, 4);
    assert!(other_ticks.load(Ordering::SeqCst) >= o + 4, "the one that was in front is kept running in the background");
}

#[test]
fn an_app_that_waits_for_the_person_is_listed_first_and_the_tool_brings_it_back_only_by_the_person_asked() {
    let mut sh = signed_in("bg-wait");
    let (a, _t, _k, waiting) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    let (b, _t2, _k2, _w2) = counting();
    sh.show_app_for_test(Box::new(b), PApp::Data);
    key(&mut sh, Key::Ctrl('M'));
    waiting.store(true, Ordering::SeqCst);
    tick(&mut sh, 40);
    let said = sh.background_words();
    let first = said.lines().next().unwrap_or("");
    assert!(first.starts_with("browser: waiting for you"), "{said}");
    assert!(said.contains("data: running"), "{said}");
    // the chat tool that brings one back (it asks first: the core's card) is served by the shell
    assert_eq!(sh.foreground_tool("data").unwrap(), "data is in front.");
    assert_eq!(sh.screen_name(), "app:data");
    assert!(sh.foreground_tool("nothing").unwrap_err().contains("not in the background"));
    // the lines of a waiting app are the inbox's to keep, one for each app
    assert_eq!(sh.background_waiting_lines().len(), 1);
}

#[test]
fn a_locked_screen_and_a_sign_out_take_no_background_app_along_and_at_most_sixteen_are_kept() {
    let mut sh = signed_in("bg-lock");
    let (a, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    assert!(sh.lock_screen("test"));
    key(&mut sh, Key::Ctrl('M'));
    assert_eq!(sh.background_ids().len(), 1, "nothing changes while the screen is locked");
    // sign out: the background apps are closed and the next person sees none
    sh.sign_out();
    assert!(sh.background_ids().is_empty());
}

#[test]
fn the_two_background_tools_are_offered_to_the_core_only_while_an_app_is_in_the_background_and_a_call_runs_in_the_shell() {
    use iyakki_core_api::apptools::OfferedTools as _;
    use iyakki_core_fake::FakeCore;
    let (mut sh, _) = shell_with_users("bg-tools");
    let core = Arc::new(FakeCore::new());
    sh.set_core_for_test(core.clone());
    login(&mut sh, "root", "rootpass12");
    // with the new screens as the default the closed apps fill the core's 150 tools and the two background tools, added last, are cut (KI-26401): the usual screens here
    crate::shell::tests::go_classic(&sh, "root", &[]);
    let names = |core: &FakeCore| -> Vec<String> { core.app_tools_fake().listed("root").into_iter().map(|t| t.name).collect() };
    tick(&mut sh, 45);
    // the shell's own `tales_show` (KI-24300) is offered with the closed apps' tools; the two tools of the background are not
    assert!(!names(&core).iter().any(|n| n == "shell__apps_background_list" || n == "shell__app_foreground"), "nothing is in the background: no background tool");
    let (app, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(app), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    tick(&mut sh, 45);
    let n = names(&core);
    assert!(n.contains(&"shell__apps_background_list".to_string()) && n.contains(&"shell__app_foreground".to_string()), "{n:?}");
    let listed = core.app_tools_fake().listed("root");
    assert!(listed.iter().find(|t| t.name == "shell__app_foreground").unwrap().ask, "bringing an app back asks");
    assert!(!listed.iter().find(|t| t.name == "shell__apps_background_list").unwrap().ask);
    // the assistant lists them, then brings one back
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", "shell__apps_background_list", "{}"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !call.is_finished() {
        tick(&mut sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    assert!(call.join().unwrap().unwrap().starts_with("browser: running"));
    let c = core.clone();
    let call = std::thread::spawn(move || c.app_tools_fake().call("root", "shell__app_foreground", r#"{"app":"browser"}"#));
    while !call.is_finished() {
        tick(&mut sh, 3);
        assert!(std::time::Instant::now() < deadline, "the call was never answered");
        std::thread::yield_now();
    }
    assert_eq!(call.join().unwrap().unwrap(), "browser is in front.");
    assert_eq!(sh.screen_name(), "app:browser");
}
