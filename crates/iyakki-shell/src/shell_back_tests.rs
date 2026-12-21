//! One way out of every tile (F-SHELL-67): the header's Back button is a real button named `Back` in the same place on every tile, it
//! leaves the tile, and a tile holding unsaved work asks (its Close card) before Back or Home lets go.

use super::tests::*;
use super::*;

const SIZES: [(u32, u32); 2] = [(1280, 720), (1920, 1080)];

fn centre(r: R) -> (i32, i32) {
    ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32)
}

fn back_hits(sh: &Shell) -> Vec<R> {
    sh.hits().iter().filter(|h| h.label == "Back").map(|h| h.rect).collect()
}

#[test]
fn every_tile_shows_one_back_button_in_the_same_place_and_it_leaves() {
    for (w, h) in SIZES {
        let (mut sh, _) = shell_with_users(&format!("back-all-{w}"));
        let mut g = Gfx::new(w, h);
        login(&mut sh, "root", "rootpass12");
        let want = back_rect(w, scale_for(w, h));
        let mut left_open = Vec::new();
        for (app, label) in tiles_for_test() {
            sh.open(app);
            if !matches!(sh.screen, Screen::App(..)) {
                left_open.push(label);
                sh.screen = Screen::Launcher;
                continue;
            }
            sh.render(&mut g);
            let hits = back_hits(&sh);
            assert_eq!(hits.len(), 1, "{label} at {w}x{h}: exactly one button named Back, got {}", hits.len());
            assert_eq!((hits[0].x, hits[0].y, hits[0].w, hits[0].h), (want.x, want.y, want.w, want.h), "{label} at {w}x{h}: Back is in the shared place");
            // the registered event leaves the tile
            sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
            assert_eq!(sh.screen_name(), "launcher", "{label} at {w}x{h}: the Back event leaves the tile");
            // and so does a click on the rectangle
            sh.open(app);
            sh.render(&mut g);
            let (x, y) = centre(want);
            sh.handle(&Event::MouseDown(x, y));
            assert_eq!(sh.screen_name(), "launcher", "{label} at {w}x{h}: a click on Back leaves the tile");
        }
        assert!(left_open.len() <= 2, "tiles that do not open for an admin in a plain test shell: {left_open:?}");
    }
}

#[test]
fn back_and_home_ask_before_dropping_unsaved_text_in_edit() {
    let (mut sh, _) = shell_with_users("back-edit");
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "root", "rootpass12");
    go_classic(&sh, "root", &[]); // the usual EDIT asks before dropping text; the new EDIT has its own test
    sh.open(PApp::Edit);
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "app:edit");
    // nothing typed: Back leaves at once
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name(), "launcher");
    sh.open(PApp::Edit);
    for c in "draft".chars() {
        sh.handle(&Event::Key(Key::Char(c)));
    }
    sh.render(&mut g);
    // Back: the editor's own Close card opens, the tile stays
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert_eq!(sh.screen_name(), "app:edit", "unsaved text: Back asks first");
    // Esc cancels the card; Home asks again, and a second press while the card is open leaves
    sh.render(&mut g);
    sh.handle(&Event::Key(Key::Esc));
    assert_eq!(sh.screen_name(), "app:edit", "Esc cancels the card");
    sh.handle(&Event::Tab(volbar_impl::HOME_TAB));
    assert_eq!(sh.screen_name(), "app:edit", "unsaved text: Home asks first");
    sh.handle(&Event::Tab(volbar_impl::HOME_TAB));
    assert_eq!(sh.screen_name(), "launcher", "a second press while the card is open leaves");
}


// F-SHELL-67 (test first): the tooltip of the Back button names the shortcut, and says so when the tile keeps Esc for itself.
#[test]
fn the_back_tooltip_names_esc_or_says_the_tile_keeps_it_and_hovering_draws_it_under_the_button() {
    for (_, label) in tiles_for_test() {
        let tip = back_tip_lines(label);
        assert!(tip[0].0.contains("Back"), "{label}: {tip:?}");
        let text: String = tip.iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join(" ");
        assert!(text.contains("Esc"), "{label}: the shortcut is named: {text}");
        assert_eq!(text.contains("keeps Esc"), ESC_STAYS.contains(&label), "{label}: only the five that keep Esc say so: {text}");
    }
    let (mut sh, _) = shell_with_users("back-tip");
    login(&mut sh, "root", "rootpass12");
    sh.open(PApp::Edit);
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    let br = back_rect(1280, scale_for(1280, 720));
    let under = |g: &Gfx| -> Vec<u8> {
        let (x0, y0) = (br.x as u32, (br.y + br.h + 8.0) as u32);
        let mut v = Vec::new();
        for y in y0..y0 + 40 {
            for x in x0..x0 + 80 {
                let i = ((y * g.width() + x) * 4) as usize;
                v.extend_from_slice(&g.rgba()[i..i + 4]);
            }
        }
        v
    };
    let before = under(&g);
    let (cx, cy) = centre(br);
    sh.handle(&Event::MouseMove(cx, cy));
    let mut g2 = Gfx::new(1280, 720);
    sh.render(&mut g2);
    assert_ne!(before, under(&g2), "the tooltip is drawn under the Back button while the pointer is on it");
}

#[test]
fn esc_leaves_every_tile_except_the_five_that_keep_it_and_back_always_leaves() {
    let (mut sh, _) = shell_with_users("back-esc-tiles");
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "root", "rootpass12");
    go_classic(&sh, "root", &[]); // the list of tiles that keep Esc is the list of the usual screens (KI-26403: the new GIT stays on Esc)
    for (app, label) in tiles_for_test() {
        sh.open(app);
        if !matches!(sh.screen, Screen::App(..)) {
            sh.screen = Screen::Launcher;
            continue;
        }
        sh.render(&mut g);
        sh.handle(&Event::Key(Key::Esc));
        let left = sh.screen_name() == "launcher";
        assert_eq!(left, !ESC_STAYS.contains(&label), "{label}: Esc on the first screen {}", if left { "left" } else { "stayed" });
        if !left {
            sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
            assert_eq!(sh.screen_name(), "launcher", "{label}: Back leaves where Esc does not");
        }
        sh.screen = Screen::Launcher;
    }
}

#[test]
fn esc_on_home_asks_before_it_signs_out() {
    let (mut sh, _) = shell_with_users("back-esc-home");
    login(&mut sh, "root", "rootpass12");
    assert_eq!(sh.screen_name(), "launcher");
    sh.handle(&Event::Key(Key::Esc));
    assert!(sh.session.is_some(), "Esc on Home asks first, it does not sign out");
}
