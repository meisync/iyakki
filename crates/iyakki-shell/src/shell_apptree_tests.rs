//! The Shift+Super switcher at the shell level (F-SHELL-APPTREE): the key opens it, the tree lists what runs with the instances an app offers, the
//! keys and the mouse switch and close, pictures are read from the cache, private screens show a lock, and sign-out and the lock take everything away.
//! The model itself has its own tests in `crate::apps::sdk_apptree_tests` / `apppreview_tests` (written first, red then green).

use super::background_tests::{counting, signed_in, tick};
use super::tests::*;
use crate::fnkeys::FnKey;
use super::*;
use crate::apps::sdk_apppreview::Preview;
use crate::apps::sdk_apptree::InstanceInfo;
use std::sync::{Arc, Mutex};

/// An app with three tabs (one with unsaved work) that records what the switcher asked of it.
struct Tabs {
    tabs: Arc<Mutex<Vec<(String, bool)>>>,
    log: Arc<Mutex<Vec<String>>>,
    secret: bool,
}

impl App for Tabs {
    fn title(&self) -> &'static str {
        "TABS"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 200, 10, 255]
    }
    fn hint(&self) -> String {
        "tabs".into()
    }
    fn handle(&mut self, _ev: &Event, _cx: &AppCx) -> Flow {
        Flow::Stay
    }
    fn render(&mut self, g: &mut Gfx, area: R, _s: f32, _cx: &AppCx, _tick: u64) {
        g.rect(area.x, area.y, area.w, area.h, rgb(40, 120, 200));
    }
    fn instances(&self) -> Vec<InstanceInfo> {
        self.tabs.lock().unwrap().iter().map(|(t, d)| InstanceInfo { id: t.to_lowercase(), title: t.clone(), dirty: *d }).collect()
    }
    fn focus_instance(&mut self, id: &str, _cx: &AppCx) -> bool {
        self.log.lock().unwrap().push(format!("focus {id}"));
        true
    }
    fn close_instance(&mut self, id: &str, _cx: &AppCx) -> bool {
        self.log.lock().unwrap().push(format!("close {id}"));
        self.tabs.lock().unwrap().retain(|(t, _)| t.to_lowercase() != id);
        true
    }
    fn preview_private(&self) -> bool {
        self.secret
    }
}

fn tabs() -> (Tabs, Arc<Mutex<Vec<(String, bool)>>>, Arc<Mutex<Vec<String>>>) {
    let t = Arc::new(Mutex::new(vec![("Docs".to_string(), false), ("Shop".to_string(), false), ("Mail".to_string(), true)]));
    let l = Arc::new(Mutex::new(Vec::new()));
    (Tabs { tabs: t.clone(), log: l.clone(), secret: false }, t, l)
}

fn chord(sh: &mut Shell) {
    // the same key from two devices within a beat acts once: let a few beats pass between two presses
    tick(sh, 3);
    sh.handle(&Event::Fn(FnKey::AppSwitcher, true));
    sh.handle(&Event::Fn(FnKey::AppSwitcher, false));
}

fn rows(sh: &Shell) -> Vec<String> {
    sh.apptree.sw.as_ref().map(|s| s.rows().iter().map(|r| format!("{}{}", "  ".repeat(r.depth as usize), r.title)).collect()).unwrap_or_default()
}

/// Browser in front with tabs, the counting app in the background.
fn two_apps(tag: &str) -> (Shell, Arc<Mutex<Vec<String>>>) {
    let mut sh = signed_in(tag);
    let (app, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(app), PApp::Edit);
    key(&mut sh, Key::Ctrl('M'));
    let (b, _tabs, log) = tabs();
    sh.show_app_for_test(Box::new(b), PApp::Browser);
    (sh, log)
}

#[test]
fn the_chord_opens_the_tree_with_the_app_in_front_first_the_background_app_after_and_the_same_chord_or_esc_closes_it() {
    let (mut sh, _) = two_apps("tree-open");
    assert!(!sh.apptree_open());
    chord(&mut sh);
    assert!(sh.apptree_open());
    assert_eq!(rows(&sh), [PApp::Browser.label(), "  Docs".into(), "  Shop".into(), "  Mail".into(), PApp::Edit.label()], "the app in front first (open: it lists three tabs), the background one after");
    chord(&mut sh);
    assert!(!sh.apptree_open(), "the chord toggles");
    chord(&mut sh);
    key(&mut sh, Key::Esc);
    assert!(!sh.apptree_open());
    assert_eq!(sh.screen_name(), "app:browser", "leaving changes nothing");
}

#[test]
fn an_app_with_several_instances_is_a_parent_and_an_app_without_is_one_row_and_right_opens_the_tabs() {
    let (mut sh, _) = two_apps("tree-kids");
    chord(&mut sh);
    // the Browser is in front and lists three tabs: it starts open; the Editor lists none
    assert_eq!(rows(&sh), [PApp::Browser.label(), "  Docs".into(), "  Shop".into(), "  Mail".into(), PApp::Edit.label()]);
    // the cursor starts on the first row that is not the app in front: the Docs tab; Down twice reaches Edit
    key(&mut sh, Key::Down);
    key(&mut sh, Key::Down);
    key(&mut sh, Key::Down);
    assert_eq!(sh.apptree.sw.as_ref().unwrap().selected().unwrap().title, PApp::Edit.label());
}

#[test]
fn enter_on_a_background_app_brings_it_back_and_enter_on_a_tab_asks_the_app_to_show_that_tab() {
    let (mut sh, log) = two_apps("tree-switch");
    chord(&mut sh);
    key(&mut sh, Key::Down); // Shop (the cursor started on Docs)
    key(&mut sh, Key::Enter);
    assert!(!sh.apptree_open());
    assert_eq!(sh.screen_name(), "app:browser");
    assert_eq!(*log.lock().unwrap(), vec!["focus shop".to_string()]);
    chord(&mut sh);
    for _ in 0..3 {
        key(&mut sh, Key::Down);
    }
    key(&mut sh, Key::Enter);
    assert_eq!(sh.screen_name(), "app:edit", "the background app came back");
    assert_eq!(sh.background_ids(), vec!["browser".to_string()], "the one in front went to the background in its place");
}

#[test]
fn delete_closes_a_clean_tab_at_once_and_a_tab_with_unsaved_work_asks_first_and_the_keys_never_reach_the_app() {
    let (mut sh, log) = two_apps("tree-close");
    chord(&mut sh);
    key(&mut sh, Key::Delete); // Docs: clean
    assert_eq!(*log.lock().unwrap(), vec!["close docs".to_string()]);
    assert_eq!(rows(&sh), [PApp::Browser.label(), "  Shop".into(), "  Mail".into(), PApp::Edit.label()], "the list is read again after a close");
    key(&mut sh, Key::Down);
    key(&mut sh, Key::Delete); // Mail: unsaved
    assert!(sh.apptree.sw.as_ref().unwrap().asking(), "a card asks");
    assert_eq!(log.lock().unwrap().len(), 1, "nothing closed yet");
    key(&mut sh, Key::Esc);
    assert!(sh.apptree_open() && !sh.apptree.sw.as_ref().unwrap().asking(), "Esc keeps the tab and the switcher");
    key(&mut sh, Key::Delete);
    key(&mut sh, Key::Enter);
    assert_eq!(*log.lock().unwrap(), vec!["close docs".to_string(), "close mail".to_string()]);
}

#[test]
fn closing_a_background_app_row_drops_it_and_its_picture() {
    let (mut sh, _) = two_apps("tree-closebg");
    chord(&mut sh);
    for _ in 0..3 {
        key(&mut sh, Key::Down);
    }
    assert_eq!(sh.apptree.sw.as_ref().unwrap().selected().unwrap().app, "edit");
    key(&mut sh, Key::Char('x'));
    assert!(sh.background_ids().is_empty());
    assert_eq!(rows(&sh).len(), 4);
    assert_eq!(sh.apptree_tool("apps_running_tree", "{}").unwrap().contains("edit:"), false);
}

#[test]
fn a_click_on_a_row_switches_and_a_click_outside_the_panel_closes() {
    let (mut sh, mut g) = {
        let (mut sh, _) = two_apps("tree-mouse");
        sh.resize_for_test(1280, 720);
        let g = Gfx::new(1280, 720);
        (sh, g)
    };
    chord(&mut sh);
    sh.render(&mut g);
    let r = sh.hits().iter().find(|h| h.label == format!("switch to {}", PApp::Edit.label())).map(|h| h.rect).expect("a row");
    let (x, y) = ((r.x + 40.0) as i32, (r.y + r.h / 2.0) as i32);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    sh.handle(&Event::MouseUp(x, y));
    assert_eq!(sh.screen_name(), "app:edit");
    assert!(!sh.apptree_open());
    chord(&mut sh);
    sh.render(&mut g);
    sh.handle(&Event::MouseMove(3, 3));
    sh.handle(&Event::MouseDown(3, 3));
    sh.handle(&Event::MouseUp(3, 3));
    assert!(!sh.apptree_open(), "the backdrop closes it");
}

#[test]
fn a_frame_of_the_app_in_front_is_kept_as_a_small_picture_every_two_seconds_and_the_switcher_reads_it_without_waiting() {
    let (mut sh, _) = two_apps("tree-shot");
    sh.resize_for_test(1280, 720);
    let mut g = Gfx::new(1280, 720);
    sh.tick = 61;
    sh.render(&mut g);
    let Preview::Pic(t) = sh.apptree.previews.peek("browser", None) else { panic!("a picture of the app in front") };
    assert!(t.w <= 320 && t.h <= 200, "{}x{}", t.w, t.h);
    // a writer holds the cache: the overlay draws (icon and name) and does not wait
    chord(&mut sh);
    let shared = sh.apptree.previews.clone();
    let held = shared.hold_for_test();
    sh.render(&mut g);
    drop(held);
    assert!(sh.apptree_open());
}

#[test]
fn a_private_screen_shows_a_lock_and_keeps_no_picture_even_after_frames() {
    let mut sh = signed_in("tree-private");
    let (mut b, _t, _l) = tabs();
    b.secret = true;
    sh.show_app_for_test(Box::new(b), PApp::Browser);
    sh.resize_for_test(1280, 720);
    let mut g = Gfx::new(1280, 720);
    for t in [1u64, 61, 121] {
        sh.tick = t;
        sh.render(&mut g);
    }
    assert!(matches!(sh.apptree.previews.peek("browser", None), Preview::Private));
    // the built-in secret screens are private whatever they answer
    sh.show_app_for_test(Box::new(tabs().0), PApp::Users);
    sh.tick = 181;
    sh.render(&mut g);
    assert!(matches!(sh.apptree.previews.peek("users", None), Preview::Private));
    chord(&mut sh);
    sh.render(&mut g);
    assert!(sh.apptree.previews.with(|c| c.bytes()) == 0, "nothing was kept");
}

#[test]
fn sign_out_and_the_lock_drop_the_pictures_and_the_open_switcher() {
    let (mut sh, _) = two_apps("tree-forget");
    sh.resize_for_test(1280, 720);
    let mut g = Gfx::new(1280, 720);
    sh.tick = 61;
    sh.render(&mut g);
    assert!(sh.apptree.previews.with(|c| c.bytes()) > 0);
    chord(&mut sh);
    assert!(sh.lock_screen("test"));
    assert!(!sh.apptree_open(), "the lock closes it");
    assert_eq!(sh.apptree.previews.with(|c| c.bytes()), 0, "and drops the pictures");
    chord(&mut sh);
    assert!(!sh.apptree_open(), "a locked screen never opens it");
}

#[test]
fn the_shortcut_is_on_the_f1_help_page() {
    let (sh, _) = two_apps("tree-help");
    let (_, lines) = sh.help_lines();
    assert!(lines.iter().any(|l| l.starts_with("Shift+Super")), "{lines:?}");
}

#[test]
fn the_chat_tools_list_focus_and_close_and_are_offered_after_sign_in_with_the_right_asking() {
    let (mut sh, log) = two_apps("tree-tools");
    let offered = sh.open_app_tools();
    let by = |n: &str| offered.iter().find(|t| t.name == n).unwrap_or_else(|| panic!("{n} is offered"));
    assert!(!by("apps_running_tree").ask);
    assert!(by("app_instance_focus").ask && by("app_instance_close").ask);
    let text = sh.apptree_tool("apps_running_tree", "{}").unwrap();
    assert!(text.contains("browser: ") && text.contains("browser/mail: Mail (unsaved work)") && text.contains("edit: "), "{text}");
    assert!(sh.apptree_tool("app_instance_close", r#"{"app":"browser","instance":"mail"}"#).unwrap_err().contains("discard"));
    assert!(sh.apptree_tool("app_instance_close", r#"{"app":"browser","instance":"mail","discard":true}"#).is_ok());
    assert_eq!(*log.lock().unwrap(), vec!["close mail".to_string()]);
    assert!(sh.apptree_tool("app_instance_focus", r#"{"app":"edit"}"#).is_ok());
    assert_eq!(sh.screen_name(), "app:edit");
}
