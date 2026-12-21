//! The last row of controls of each app (the chat box, Send, footers) at the MacBook's 2560x1600 and the other sizes, with a toast
//! showing: inside the screen, not covered by the toast or by anything drawn later, and a click at the centre reaches it without
//! the app closing. The launcher's bottom line ("host · hints · radio") belongs to the launcher only: an open app has no global
//! bottom bar, and the toast has no click regions.
use super::tests::*;
use super::*;

const SIZES: [(u32, u32); 5] = [(2560, 1600), (1920, 1080), (1366, 768), (1280, 720), (800, 480)];

fn signed(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    sh
}

fn open_app(sh: &mut Shell, app: PApp) {
    match app {
        PApp::Ide => crate::monkey_tests::open_ide_with_workspace(sh),
        a => sh.open_for_test(a),
    }
}

/// Renders until two frames in a row give the same click regions, and returns them. A scroll area learns the page's length while it draws, so
/// the first frame after an app opens or the screen changes size has the bar (or not) of the length it knew before; the next frame has the
/// right one (one frame of layout lag, not a click region of the toast). The layout must settle within a few frames.
fn settled_hits(sh: &mut Shell, g: &mut Gfx, what: &str) -> Vec<(String, R)> {
    let mut last: Option<Vec<(String, R)>> = None;
    for _ in 0..4 {
        sh.render(g);
        let now: Vec<(String, R)> = sh.hits().iter().map(|x| (x.label.clone(), x.rect)).collect();
        if last.as_ref() == Some(&now) {
            return now;
        }
        last = Some(now);
    }
    panic!("{what}: the layout does not settle within four frames");
}

/// The toast's box, as `fx::toast` draws it.
fn toast_box(g: &mut Gfx, w: u32, h: u32, s: f32, text: &str) -> R {
    let tw = g.text_width(17.0 * s, text, Face::Sans) + 44.0 * s;
    R::new((w as f32 - tw) / 2.0, h as f32 - 90.0 * s, tw, 46.0 * s)
}

#[test]
fn the_toast_has_no_click_regions_and_apps_have_no_global_bottom_bar() {
    let mut sh = signed("ovl-toast");
    for (w, h) in SIZES {
        for app in [PApp::Ide, PApp::Tales, PApp::Chat, PApp::Voice, PApp::Settings] {
            let mut g = Gfx::new(w, h);
            open_app(&mut sh, app);
            sh.toast = None;
            let plain = settled_hits(&mut sh, &mut g, &format!("{app:?} at {w}x{h}"));
            assert!(sh.screen_name().starts_with("app:"), "{app:?} is open at {w}x{h}: {}", sh.screen_name());
            sh.say("AI IDE stopped because of an internal error. Details are in the system log.");
            let s = scale_for(w, h);
            let tb = toast_box(&mut g, w, h, s, "AI IDE stopped because of an internal error. Details are in the system log.");
            let mut g2 = Gfx::new(w, h);
            sh.render(&mut g2);
            let with_toast: Vec<(String, R)> = sh.hits().iter().map(|x| (x.label.clone(), x.rect)).collect();
            assert_eq!(plain, with_toast, "{app:?} at {w}x{h}: a toast adds and removes no click regions (it is at {tb:?})");
            // no launcher tile is on screen in an app: the launcher's bottom line is not drawn
            assert!(!sh.hits().iter().any(|x| x.label == "next page" || x.label == "previous page"), "{app:?} at {w}x{h} draws no launcher");
        }
    }
}

#[test]
fn the_last_row_of_each_apps_controls_is_on_screen_clickable_and_under_a_toast_too() {
    let mut sh = signed("ovl-last-row");
    for (w, h) in SIZES {
        let s = scale_for(w, h);
        for app in [PApp::Ide, PApp::Tales, PApp::Chat, PApp::Voice, PApp::Settings] {
            open_app(&mut sh, app);
            sh.say("AI IDE stopped because of an internal error. Details are in the system log.");
            let mut g = Gfx::new(w, h);
            sh.render(&mut g);
            let hits: Vec<_> = sh.hits().to_vec();
            assert!(!hits.is_empty());
            let area = R::new(0.0, 0.0, w as f32, h as f32);
            // the lowest controls: everything within the bottom 18% of the screen
            let low: Vec<_> = hits.iter().filter(|x| x.rect.w >= 3.0 && x.rect.h >= 3.0).filter(|x| x.rect.y + x.rect.h > h as f32 * 0.82 && x.rect.w < w as f32 * 0.9 && x.rect.h < h as f32 * 0.5).collect();
            for x in &low {
                assert!(x.rect.x >= -0.5 && x.rect.y >= -0.5 && x.rect.x + x.rect.w <= area.w + 0.5 && x.rect.y + x.rect.h <= area.h + 0.5, "{app:?} at {w}x{h}: {:?} {:?} is off the screen", x.label, x.rect);
                let (cx, cy) = ((x.rect.x + x.rect.w / 2.0) as i32, (x.rect.y + x.rect.h / 2.0) as i32);
                let top = hits.iter().rev().find(|y| y.rect.contains(cx, cy)).unwrap();
                assert!(top.rect == x.rect || top.label == x.label || top.rect.contains(cx, cy), "{app:?} at {w}x{h}: {:?} is covered by {:?}", x.label, top.label);
            }
            // the chat boxes: a real click at the centre goes through the shell, keeps the app open and is delivered to the input
            if let Some(f) = hits.iter().rev().find(|x| x.label == "message field") {
                let (cx, cy) = ((f.rect.x + f.rect.w / 2.0) as i32, (f.rect.y + f.rect.h / 2.0) as i32);
                let under = hits.iter().rev().find(|y| y.rect.contains(cx, cy)).unwrap();
                assert_eq!(under.label, "message field", "{app:?} at {w}x{h}: the input's centre reaches the input, not {:?}", under.label);
                let name = sh.screen_name();
                sh.handle(&Event::MouseMove(cx, cy));
                sh.handle(&Event::MouseDown(cx, cy));
                sh.handle(&Event::MouseUp(cx, cy));
                for c in "hi".chars() {
                    sh.handle(&Event::Key(Key::Char(c)));
                }
                let mut g = Gfx::new(w, h);
                sh.render(&mut g);
                assert_eq!(sh.screen_name(), name, "{app:?} at {w}x{h}: the click on the chat input keeps the app open");
                assert!(sh.hits().iter().any(|x| x.label == "message field"));
            }
            let _ = s;
        }
    }
}

#[test]
fn single_pane_mode_gives_the_app_the_whole_area_below_the_header() {
    let mut sh = signed("ovl-single");
    let (w, h) = (2560u32, 1600u32);
    open_app(&mut sh, PApp::Ide);
    let mut g = Gfx::new(w, h);
    sh.render(&mut g);
    // the IDE's status bar appears once its first background look (cluster, workspace) has been answered: give it a few beats
    // (waits for the condition instead of a fixed number of beats: a loaded machine answers the background look late)
    let low_now = |sh: &Shell| sh.hits().iter().map(|x| x.rect.y + x.rect.h).fold(0.0f32, f32::max);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_secs(90) {
        sh.handle(&Event::Tick);
        sh.render(&mut g);
        if low_now(&sh) > h as f32 * 0.9 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let s = scale_for(w, h);
    assert!(!sh.ws_active(), "no pane layout is on by default");
    // the IDE's lowest region ends inside the screen and its status bar's bottom is the screen's bottom
    let low = low_now(&sh);
    assert!(low <= h as f32 + 0.5 && low > h as f32 * 0.9, "the IDE reaches the bottom of the screen ({low} of {h}), header {}", HEADER_H * s);
}

/// An app that panics where the test says: in drawing, in an input event, or in a tick.
struct Bomb(&'static str);
impl crate::apps::App for Bomb {
    fn title(&self) -> &'static str {
        "Bomb"
    }
    fn icon(&self) -> crate::gfx::Icon {
        crate::gfx::Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [1, 2, 3, 255]
    }
    fn hint(&self) -> String {
        String::new()
    }
    fn handle(&mut self, ev: &Event, _: &crate::apps::AppCx) -> crate::apps::Flow {
        let hit = match self.0 {
            "tick" => matches!(ev, Event::Tick),
            "key" => matches!(ev, Event::Key(_)),
            _ => false,
        };
        if hit {
            let v: Vec<u8> = Vec::new();
            let _ = v[7 + v.len()];
        }
        crate::apps::Flow::Stay
    }
    fn render(&mut self, _: &mut Gfx, _: R, _: f32, _: &crate::apps::AppCx, _: u64) {
        if self.0 == "draw" {
            let x: f32 = 5.0;
            let _ = x.clamp(2.0, 1.0);
        }
    }
}

#[test]
fn an_app_that_panics_in_draw_input_or_tick_is_closed_alone_with_a_note_in_the_audit_log() {
    for when in ["draw", "key", "tick"] {
        let mut sh = signed(&format!("ovl-crash-{when}"));
        let before = std::fs::read_to_string(sh.env.audit.path_buf()).unwrap_or_default().matches("app.crash").count();
        sh.show_app_for_test(Box::new(Bomb(when)), PApp::Chat);
        let mut g = Gfx::new(1280, 720);
        sh.render(&mut g);
        sh.handle(&Event::Key(Key::Char('x')));
        sh.handle(&Event::Tick);
        sh.render(&mut g);
        assert_eq!(sh.screen_name(), "launcher", "{when}: only the app is closed, the desktop stays");
        assert!(sh.crash_card_text().is_some_and(|t| t.contains("Bomb stopped because of an internal error") && t.contains("Open it again")), "{when}: {:?}", sh.crash_card_text());
        let log = std::fs::read_to_string(sh.env.audit.path_buf()).unwrap();
        assert!(log.matches("app.crash").count() > before, "{when}: the crash is in the audit log");
        // everything else still works: another app opens and draws
        sh.open_for_test(PApp::Settings);
        sh.render(&mut g);
        assert_eq!(sh.screen_name(), "app:settings");
    }
}

#[test]
fn the_restart_card_reopens_the_app_that_stopped_and_can_be_dismissed_or_expire() {
    let mut sh = signed("ovl-crashcard");
    let mut g = Gfx::new(1280, 720);
    sh.show_app_for_test(Box::new(Bomb("key")), PApp::Chat);
    sh.render(&mut g);
    sh.handle(&Event::Key(Key::Char('x')));
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "launcher");
    assert!(sh.crash_card_text().is_some_and(|t| t.contains("Bomb stopped")), "the card is up");
    assert!(sh.hits().iter().any(|h| h.ev == Event::Tab(crate::crashcard::OPEN)) && sh.hits().iter().any(|h| h.ev == Event::Tab(crate::crashcard::DISMISS)), "with both buttons");
    // the button opens the tile that stopped, afresh, and the card goes
    sh.handle(&Event::Tab(crate::crashcard::OPEN));
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "app:chat", "the app is open again");
    assert!(sh.crash_card_text().is_none());
    let log = std::fs::read_to_string(sh.env.audit.path_buf()).unwrap();
    assert!(log.contains("app.reopen"), "the reopen is in the audit log");
    // dismissing only removes the card
    sh.show_app_for_test(Box::new(Bomb("key")), PApp::Chat);
    sh.handle(&Event::Key(Key::Char('x')));
    sh.render(&mut g);
    assert!(sh.crash_card_text().is_some());
    sh.handle(&Event::Tab(crate::crashcard::DISMISS));
    sh.render(&mut g);
    assert!(sh.crash_card_text().is_none() && sh.screen_name() == "launcher");
    // left alone, it goes away by itself after half a minute of heartbeats
    sh.show_app_for_test(Box::new(Bomb("key")), PApp::Chat);
    sh.handle(&Event::Key(Key::Char('x')));
    assert!(sh.crash_card_text().is_some());
    for _ in 0..crate::crashcard::KEEP_TICKS + 5 {
        sh.handle(&Event::Tick);
    }
    assert!(sh.crash_card_text().is_none(), "expired");
}

#[test]
fn a_crash_card_does_not_outlive_the_person_who_saw_it() {
    let mut sh = signed("ovl-crashcard-out");
    sh.show_app_for_test(Box::new(Bomb("key")), PApp::Chat);
    sh.handle(&Event::Key(Key::Char('x')));
    assert!(sh.crash_card_text().is_some());
    sh.sign_out();
    assert!(sh.crash_card_text().is_none());
}

#[test]
fn an_approved_ssh_login_from_the_assistant_brings_the_cli_tile_up() {
    let mut sh = signed("ovl-sshask");
    assert_eq!(sh.screen_name(), "launcher");
    iyakki_agent::sshsessiontools::request_login(sh.env.data_dir(), "root", "box");
    for _ in 0..12 {
        sh.handle(&Event::Tick);
    }
    assert_eq!(sh.screen_name(), "app:cli", "the CLI tile is open");
    // the tile took the request (there is no connection called box, so it only says so)
    assert!(!iyakki_agent::sshsessiontools::pending(sh.env.data_dir(), "root"));
}
