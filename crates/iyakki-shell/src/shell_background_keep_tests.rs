//! F-SDK-7412, the two parts that were left (written test first): the list of background apps goes into the resume ticket the core keeps (so a restart of the screen
//! program brings the apps back to the background, not to the front), and an app that waits for the person leaves ONE line in the inbox.

use super::tests::*;
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn signed_in(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    assert_eq!(sh.screen_name(), "launcher");
    sh
}

/// An app that can say it waits for the person.
struct Waits {
    waiting: Arc<std::sync::atomic::AtomicBool>,
    ticks: Arc<AtomicU64>,
}

impl App for Waits {
    fn title(&self) -> &'static str {
        "WAITS"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 200, 10, 255]
    }
    fn hint(&self) -> String {
        "waits".into()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        if matches!(ev, Event::Tick) {
            self.ticks.fetch_add(1, Ordering::SeqCst);
        }
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
    fn status(&self, _cx: &AppCx) -> Option<iyakki_core_api::AppStatus> {
        self.waiting.load(Ordering::SeqCst).then(|| iyakki_core_api::AppStatus { kind: iyakki_core_api::StatusKind::Attention, line: "a card waits".into(), count: 1, needs: None })
    }
}

fn waits() -> (Waits, Arc<std::sync::atomic::AtomicBool>) {
    let w = Arc::new(std::sync::atomic::AtomicBool::new(false));
    (Waits { waiting: w.clone(), ticks: Default::default() }, w)
}

fn tick(sh: &mut Shell, n: usize) {
    for _ in 0..n {
        sh.handle(&Event::Tick);
    }
}

fn lines(sh: &Shell) -> Vec<String> {
    sh.services_for_demo().inbox().list("root").into_iter().filter(|n| n.title.contains("waits for you")).map(|n| n.title).collect()
}

#[test]
fn an_app_that_waits_for_the_person_leaves_one_inbox_line_for_each_time_it_waits() {
    let mut sh = signed_in("bg-inbox");
    let (a, waiting) = waits();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    tick(&mut sh, 40);
    assert!(lines(&sh).is_empty(), "an app that only runs says nothing");
    waiting.store(true, Ordering::SeqCst);
    tick(&mut sh, 40);
    assert_eq!(lines(&sh).len(), 1, "one line while it waits: {:?}", lines(&sh));
    tick(&mut sh, 80);
    assert_eq!(lines(&sh).len(), 1, "not a line at every look");
    // the line points at the app
    let n = sh.services_for_demo().inbox().list("root").into_iter().find(|n| n.title.contains("waits for you")).unwrap();
    assert_eq!(n.link.as_ref().map(|l| l.app.as_str()), Some("browser"));
    // it stops waiting and waits again: a new line
    waiting.store(false, Ordering::SeqCst);
    tick(&mut sh, 40);
    waiting.store(true, Ordering::SeqCst);
    tick(&mut sh, 40);
    assert_eq!(lines(&sh).len(), 2);
}

#[test]
fn the_background_apps_ride_in_the_ids_of_the_ticket_and_come_back_to_the_background() {
    let mut sh = signed_in("bg-ticket");
    let (a, _w) = waits();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    let (b, _w2) = waits();
    sh.show_app_for_test(Box::new(b), PApp::Data);
    // the ids: the background app is named with the `bg-` mark, the one in front last
    assert_eq!(sh.open_app_ids(), vec!["bg-browser".to_string(), "data".to_string()]);
    // a new screen program reads them back: the front app in front, the other in the background (not in front, not lost)
    let mut sh2 = signed_in("bg-ticket2");
    sh2.reopen_apps(&["bg-browser".to_string(), "data".to_string()]);
    assert_eq!(sh2.screen_name(), "app:data");
    assert_eq!(sh2.background_ids(), vec!["browser".to_string()]);
    // a mark on an app the person's role may not open, a bad id or a mark alone opens nothing
    let mut sh3 = signed_in("bg-ticket3");
    sh3.reopen_apps(&["bg-".to_string(), "bg-nothing".to_string(), "bg-inbox".to_string()]);
    assert!(sh3.background_ids().is_empty());
    assert_eq!(sh3.screen_name(), "launcher");
}

// F-SDK-9979: an app in the background hands its own state to the core with the list, and gets it back when the new screen program puts it in the background again.
struct Holds {
    held: std::cell::RefCell<String>,
}

impl App for Holds {
    fn title(&self) -> &'static str {
        "HOLDS"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 10, 200, 255]
    }
    fn hint(&self) -> String {
        "holds".into()
    }
    fn handle(&mut self, _ev: &Event, _cx: &AppCx) -> Flow {
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
    fn open_item(&mut self, item: &str, _cx: &AppCx) {
        *self.held.borrow_mut() = item.to_string();
    }
    fn resume_item(&self) -> Option<String> {
        Some(self.held.borrow().clone()).filter(|h| !h.is_empty())
    }
}

#[test]
fn the_state_of_a_background_app_rides_with_the_list_under_its_marked_id_and_the_front_app_keeps_its_own() {
    let mut sh = signed_in("bg-state");
    sh.show_app_for_test(Box::new(Holds { held: std::cell::RefCell::new("state:day=2027-03-14".into()) }), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    sh.show_app_for_test(Box::new(Holds { held: std::cell::RefCell::new("/work/a.rs".into()) }), PApp::Data);
    // the ticket's ids and items agree: the same string names the app in both (the core drops an item whose app is not in the list)
    assert_eq!(sh.open_app_ids(), vec!["bg-browser".to_string(), "data".to_string()]);
    assert_eq!(sh.open_app_items(), vec![("bg-browser".to_string(), "state:day=2027-03-14".to_string()), ("data".to_string(), "/work/a.rs".to_string())]);
    // an app that holds nothing leaves no item
    let mut sh2 = signed_in("bg-state-none");
    sh2.show_app_for_test(Box::new(Holds { held: std::cell::RefCell::new(String::new()) }), PApp::Browser);
    key(&mut sh2, Key::Ctrl('M'));
    assert!(sh2.open_app_items().is_empty());
}

#[test]
fn a_new_screen_program_hands_the_state_back_to_the_apps_it_puts_in_the_background() {
    // the first user is CALENDAR: the day and the page it held come back with it, in the background
    let mut sh = signed_in("bg-state-back");
    let items = vec![("bg-calendar".to_string(), "state:day=2027-03-14;page=clock".to_string()), ("data".to_string(), "/work/a.rs".to_string())];
    let handed = sh.reopen_apps_with(&["bg-calendar".to_string(), "data".to_string()], &items);
    assert_eq!(handed, vec!["calendar".to_string(), "data".to_string()], "the apps that were handed an item, the background one first");
    assert_eq!(sh.background_ids(), vec!["calendar".to_string()]);
    assert_eq!(sh.screen_name(), "app:data");
    // an item for an app that is not in the ids is not handed to anyone
    let mut sh3 = signed_in("bg-state-stray");
    let handed = sh3.reopen_apps_with(&["bg-calendar".to_string()], &[("bg-data".to_string(), "x".to_string())]);
    assert!(handed.is_empty());
}
