//! The IYAKKI menu and the installer indicator through the shell: the name opens the menu, keys and clicks work and close it,
//! Quick install (now Store -> Setup) starts detached jobs (a stand-in script, never the real `iyakki`, no network), the indicator appears beside the
//! clock in the launcher and in an app's header without covering anything, and it opens the list of installs with live logs.
use iyakki_agent::facets_h::RealServices as _;

use super::tests::*;
use super::*;

const SIZES: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (1024, 600), (800, 480)];

fn hit(sh: &Shell, label: &str) -> Option<R> {
    sh.hits().iter().find(|h| h.label == label).map(|h| h.rect)
}

/// The installer indicator's box, whatever it says.
fn indicator(sh: &Shell) -> Option<R> {
    sh.hits().iter().find(|h| h.ev == Event::Tab(crate::installpop::INDICATOR)).map(|h| h.rect)
}

fn center(r: &R) -> (i32, i32) {
    ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32)
}

fn press(sh: &mut Shell, r: R) {
    let (x, y) = center(&r);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
}

/// In the Store's Setup tab: search for `word`, open the first tile's popup, and the primary button of `item` (None when it is not offered).
fn setup_button(sh: &mut Shell, g: &mut Gfx, word: &str, item: iyakki_shared::quickinstall::Item) -> Option<Event> {
    use crate::apps::store::setup::PRIMARY;
    sh.render(g);
    key(sh, Key::Char('/'));
    for c in word.chars() {
        key(sh, Key::Char(c));
    }
    key(sh, Key::Enter);
    sh.render(g);
    // Enter on the tile opens its popup, where the buttons are
    key(sh, Key::Enter);
    sh.render(g);
    let idx = iyakki_shared::quickinstall::Item::ALL.iter().position(|i| *i == item).unwrap();
    sh.hits().iter().find(|h| h.ev == Event::Tab(PRIMARY + idx)).map(|h| h.ev.clone())
}

/// A stand-in for `iyakki quick-install`: prints steps like the real one, then waits a little.
fn fake_launch(tag: &str, secs: &str) -> iyakki_shared::quickinstall::Launch {
    use std::os::unix::fs::PermissionsExt;
    let d = std::env::temp_dir().join(format!("iyakki-brand-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("fake-iyakki");
    std::fs::write(&p, format!("#!/bin/sh\necho \"[1/2] installing $2\"\nsleep {secs}\necho \"[2/2] done $2\"\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    iyakki_shared::quickinstall::Launch { exe: p, data: d.join("data") }
}

fn stop_all(sh: &Shell) {
    let user = sh.session.as_ref().unwrap().user.clone();
    for j in sh.env.services.jobs().list(&user) {
        let _ = sh.env.services.jobs().stop(&user, &j.id, std::time::Duration::from_millis(500));
    }
}

#[test]
fn the_name_in_the_top_bar_opens_the_menu_and_esc_a_click_outside_and_f10_close_it() {
    let (mut sh, _) = shell_with_users("brand-open");
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "root", "rootpass12");
    sh.render(&mut g);
    let name = hit(&sh, "IYAKKI menu").expect("the name is clickable");
    press(&mut sh, name);
    assert!(sh.brand.open);
    sh.render(&mut g);
    for e in sh.brand.shown() {
        assert!(hit(&sh, e.1).is_some(), "entry {}", e.1);
    }
    assert!(hit(&sh, "IYAKKI menu").is_none(), "while open only the menu takes clicks");
    // keys: Down, Enter opens a page, Esc back, Esc closes
    key(&mut sh, Key::Down);
    key(&mut sh, Key::Down);
    key(&mut sh, Key::Enter);
    assert_eq!(sh.brand.page, crate::brandmenu::Page::Media);
    key(&mut sh, Key::Esc);
    assert!(sh.brand.open && sh.brand.page == crate::brandmenu::Page::Menu);
    key(&mut sh, Key::Esc);
    assert!(!sh.brand.open);
    assert_eq!(sh.screen_name(), "launcher", "Esc closed the menu, it did not sign out");
    // a click outside closes it
    key(&mut sh, Key::F(10));
    sh.render(&mut g);
    assert!(sh.brand.open);
    sh.handle(&Event::MouseDown(1200, 700));
    assert!(!sh.brand.open);
    // F10 opens it inside an app too, under the header
    assert!(sh.open_for_demo("chat"));
    key(&mut sh, Key::F(10));
    sh.render(&mut g);
    assert!(sh.brand.open && sh.brand.panel(1280, 720, scale_for(1280, 720)).y >= HEADER_H * scale_for(1280, 720));
    key(&mut sh, Key::F(10));
    assert!(!sh.brand.open);
    assert_eq!(sh.screen_name(), "app:chat");
}

#[test]
fn quick_install_starts_jobs_the_indicator_shows_them_beside_the_clock_and_opens_their_logs() {
    let (mut sh, _) = shell_with_users("brand-install");
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "root", "rootpass12");
    // Q-RETIRE-1208: the SDK Store is the default; these two drive the usual Setup tab's install jobs, the screen `classic-store` opens
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "classic-store").unwrap();
    sh.quick_launch = Some(fake_launch("install", "15"));
    sh.render(&mut g);
    assert!(indicator(&sh).is_none(), "no indicator while nothing installs");
    key(&mut sh, Key::F(10));
    key(&mut sh, Key::Char('q'));
    assert!(!sh.brand.open, "the entry hands over to the Store");
    assert_eq!(sh.screen_name(), "app:store");
    // Claude Code (its runtime, Node.js, first when the machine has none)
    let ev = setup_button(&mut sh, &mut g, "claude", iyakki_shared::quickinstall::Item::ClaudeCode).expect("an Install button for Claude Code");
    sh.handle(&ev);
    let jobs = iyakki_agent::quickinstall::install_jobs(&sh.env.services.real().jobs, "root");
    assert!(jobs.iter().any(|j| j.label.starts_with("Install Claude Code (")), "the job says what it installs (after Node.js when that is missing): {:?}", jobs.iter().map(|j| j.label.clone()).collect::<Vec<_>>());
    assert!(sh.env.audit.recent(5).iter().any(|l| l.contains("quickinstall.start") && l.contains("claude-code")));
    // while it runs the card's button is the log, which opens the installer list in the top bar
    sh.render(&mut g);
    let ev = sh.hits().iter().find(|h| h.label == "View log").map(|h| h.ev.clone()).expect("the card now offers the log");
    sh.handle(&ev);
    assert!(sh.installs.open, "View log opens the installer list");
    key(&mut sh, Key::Esc);
    assert!(!sh.installs.open);
    // the indicator, beside the clock, apart from it and from the name
    sh.render(&mut g);
    let ind = indicator(&sh).expect("the indicator");
    assert!(sh.hits().iter().any(|h| h.label.contains("install") && h.label.contains("running")), "it says what it is");
    let clock = hit(&sh, "clock").expect("the clock");
    assert!(ind.x + ind.w <= clock.x + 0.5, "left of the clock: {ind:?} {clock:?}");
    assert!((ind.y + ind.h / 2.0 - (clock.y + clock.h / 2.0)).abs() < 12.0, "on the clock's line");
    // it animates: frames are asked for while the job runs
    let mut due = false;
    for _ in 0..12 {
        sh.handle(&Event::Tick);
        due |= sh.take_stale();
    }
    assert!(due, "the ring turns");
    // a click opens the list of installs; Log shows the live output; Esc closes the log, then the list
    press(&mut sh, ind);
    assert!(sh.installs.open);
    sh.render(&mut g);
    let t0 = std::time::Instant::now();
    while !sh.installs.jobs().first().is_some_and(|j| j.last_line.contains("installing")) {
        assert!(t0.elapsed() < std::time::Duration::from_secs(60), "the job never printed");
        std::thread::sleep(std::time::Duration::from_millis(100));
        sh.handle(&Event::Tick);
        if let Some(cx) = sh.cx() {
            sh.installs.poll(&cx, true);
        }
    }
    sh.render(&mut g);
    let log = hit(&sh, "Log").expect("a Log button on the row");
    press(&mut sh, log);
    assert!(sh.installs.log_open());
    sh.render(&mut g);
    assert!(hit(&sh, "Close").is_some(), "the log view is drawn");
    key(&mut sh, Key::Esc);
    assert!(sh.installs.open && !sh.installs.log_open(), "Esc closes the log first");
    key(&mut sh, Key::Esc);
    assert!(!sh.installs.open);
    // inside an app the indicator sits left of the header's clock
    assert!(sh.open_for_demo("chat"));
    sh.render(&mut g);
    let ind = indicator(&sh).expect("the indicator in the app header");
    let clock = hit(&sh, "clock").expect("the header clock");
    assert!(ind.x + ind.w <= clock.x + 0.5 && ind.y + ind.h <= HEADER_H * scale_for(1280, 720) + 0.5);
    stop_all(&sh);
}

#[test]
fn the_indicator_fits_with_every_header_control_at_four_sizes() {
    let (mut sh, _) = shell_with_users("brand-fit");
    login(&mut sh, "root", "rootpass12");
    // Q-RETIRE-1208: the SDK Store is the default; these two drive the usual Setup tab's install jobs, the screen `classic-store` opens
    sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "classic-store").unwrap();
    sh.quick_launch = Some(fake_launch("fit", "20"));
    let mut g0 = Gfx::new(1280, 720);
    key(&mut sh, Key::F(10));
    key(&mut sh, Key::Char('q'));
    let ev = setup_button(&mut sh, &mut g0, "copilot", iyakki_shared::quickinstall::Item::Copilot).expect("Install");
    sh.handle(&ev);
    sh.open_for_demo("launcher");
    if let Some(cx) = sh.cx() {
        sh.installs.poll(&cx, true);
    }
    for app in ["launcher", "chat"] {
        if app == "chat" {
            assert!(sh.open_for_demo("chat"));
        }
        for (w, h) in SIZES {
            let mut g = Gfx::new(w, h);
            sh.resize_for_test(w, h);
            sh.render(&mut g);
            let Some(ind) = indicator(&sh) else {
                assert!(w <= 1024, "{app} {w}x{h}: only a narrow screen may hide the indicator");
                continue;
            };
            assert!(ind.x >= 0.0 && ind.x + ind.w <= w as f32, "{app} {w}x{h}");
            for other in sh.hits().iter().filter(|x| x.ev != Event::Tab(crate::installpop::INDICATOR) && x.rect.y < 80.0 * scale_for(w, h) && x.rect.h < 80.0 * scale_for(w, h)) {
                let r = other.rect;
                let apart = ind.x + ind.w <= r.x + 0.5 || r.x + r.w <= ind.x + 0.5 || ind.y + ind.h <= r.y + 0.5 || r.y + r.h <= ind.y + 0.5;
                assert!(apart, "{app} {w}x{h}: the indicator covers {} {r:?} ({ind:?})", other.label);
            }
        }
    }
    stop_all(&sh);
}

#[test]
fn an_ordinary_account_cannot_install_from_store_setup_and_the_media_page_checks_the_file() {
    let (mut sh, _) = shell_with_users("brand-user");
    login(&mut sh, "alice", "alicepass1");
    sh.quick_launch = Some(fake_launch("user", "1"));
    let mut g = Gfx::new(1280, 720);
    key(&mut sh, Key::F(10));
    key(&mut sh, Key::Char('q'));
    assert_eq!(sh.screen_name(), "app:store");
    assert!(setup_button(&mut sh, &mut g, "claude", iyakki_shared::quickinstall::Item::ClaudeCode).is_none(), "no Install button for an ordinary account: the popup is read-only");
    assert!(iyakki_agent::quickinstall::install_jobs(&sh.env.services.real().jobs, "alice").is_empty());
    assert!(!sh.hits().iter().any(|h| h.ev == Event::Tab(crate::apps::store::setup::INSTALL_ALL)));
    sh.open_for_demo("launcher");
    key(&mut sh, Key::F(10));
    key(&mut sh, Key::Char('m'));
    assert_eq!(sh.brand.page, crate::brandmenu::Page::Media);
    for c in "/no/such/file.mp4".chars() {
        key(&mut sh, Key::Char(c));
    }
    key(&mut sh, Key::Enter);
    assert!(sh.brand.note.as_ref().is_some_and(|n| !n.1 && n.0.contains("No such file")), "{:?}", sh.brand.note);
    // the Mac page asks the Devices reader and leads to STORE -> Drivers
    key(&mut sh, Key::Esc);
    key(&mut sh, Key::Char('d'));
    assert_eq!(sh.brand.page, crate::brandmenu::Page::Mac);
    key(&mut sh, Key::Enter);
    assert!(!sh.brand.open, "Enter left for STORE \u{2192} Drivers");
}

#[test]
fn the_clock_is_visible_in_an_app_header_not_painted_over_by_the_header_band() {
    let (mut sh, _) = shell_with_users("brand-clock");
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "root", "rootpass12");
    assert!(sh.open_for_demo("chat"));
    sh.render(&mut g);
    let c = hit(&sh, "clock").expect("the header clock");
    assert_eq!(sh.hits().iter().filter(|h| h.label == "clock").count(), 1, "one click region");
    let mut bright = 0;
    for y in c.y as u32..(c.y + c.h) as u32 {
        for x in c.x as u32..(c.x + c.w) as u32 {
            let o = ((y * g.width() + x) * 4) as usize;
            let p = &g.rgba()[o..o + 3];
            if p.iter().all(|v| *v > 180) {
                bright += 1;
            }
        }
    }
    assert!(bright > 30, "the time's text is drawn on top: {bright} bright pixels");
}

#[test]
fn the_menu_entry_quick_install_and_its_key_open_the_store_on_the_setup_tab() {
    // Q-RETIRE-1208: by default the SDK Store opens on its Setup page (its Software, Hardware and Services pages); `classic-store` opens the usual Setup tab
    for classic in [false, true] {
        let (mut sh, _) = shell_with_users(if classic { "brand-redirect-classic" } else { "brand-redirect" });
        let mut g = Gfx::new(1280, 720);
        login(&mut sh, "root", "rootpass12");
        if classic {
            sh.cx_for_test().unwrap().core.app_data().set("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, "classic-store").unwrap();
        }
        for how in ["key", "click"] {
            sh.open_for_demo("launcher");
            key(&mut sh, Key::F(10));
            sh.render(&mut g);
            if how == "key" {
                key(&mut sh, Key::Char('q'));
            } else {
                let r = hit(&sh, "Quick install").expect("the entry is still in the menu");
                press(&mut sh, r);
            }
            assert!(!sh.brand.open && sh.screen_name() == "app:store", "{how}");
            sh.render(&mut g);
            if classic {
                // the usual Setup tab is showing: its search box and filter chips are on screen, and its tab is there
                assert!(hit(&sh, "Setup").is_some() && hit(&sh, "Not installed").is_some(), "{how}: the usual Setup tab is open");
            } else {
                assert!(hit(&sh, "Software").is_some() && hit(&sh, "Hardware").is_some() && hit(&sh, "Services").is_some(), "{how}: the SDK Setup page is open");
            }
        }
    }
}
