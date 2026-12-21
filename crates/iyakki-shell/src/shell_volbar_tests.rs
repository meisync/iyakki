//! The home screen's top bar: the Settings icon (no Settings tile on the grid) and the speaker icon on IYAKKI's one master volume:
//! its states, click, wheel, drag, hold and the keyboard, the missing sound output, and the bar at four screen sizes.
use iyakki_agent::facets_h::RealServices as _;

use super::tests::*;
use super::volbar_impl::{pct_at, pop_rects, Speaker};
use super::*;
use crate::fnkeys::OsdKind;

const SIZES: [(u32, u32); 4] = [(1280, 720), (1024, 600), (800, 480), (480, 600)];

fn centre(r: R) -> (i32, i32) {
    ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32)
}

fn signed(tag: &str, who: (&str, &str)) -> (Shell, Gfx) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, who.0, who.1);
    sh.fnk.sound_probe = Some(true);
    let mut g = Gfx::new(1280, 720);
    // the first beats read the voice policy and the bar gains its microphone sign (My IYAKKI is the default agent): let the bar settle
    // before any test reads an icon's place, as a person does who taps after the bar has come up
    sh.render(&mut g);
    for _ in 0..3 {
        sh.handle(&Event::Tick);
    }
    sh.render(&mut g);
    (sh, g)
}

fn vol(sh: &Shell) -> (u32, bool) {
    let m = sh.env.services.real().master();
    (m.percent, m.muted)
}

fn set_vol(sh: &Shell, pct: u32, muted: bool) {
    sh.env.services.update_sound(|s| {
        s.volume_pct = pct;
        s.muted = muted;
    })
    .unwrap();
}

/// Press, optionally move, and let go, as a mouse does.
fn click_at(sh: &mut Shell, g: &mut Gfx, r: R) {
    let (x, y) = centre(r);
    sh.render(g);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    sh.handle(&Event::MouseUp(x, y));
    sh.render(g);
}

fn icon(sh: &Shell) -> R {
    sh.speaker_rect().expect("the speaker is in the bar")
}

#[test]
fn settings_is_not_a_tile_but_an_icon_in_the_top_bar_that_opens_it() {
    let (mut sh, mut g) = signed("vb-settings", ("root", "rootpass12"));
    assert!(!sh.visible_tiles().iter().any(|t| t.app == PApp::Settings), "no Settings tile in the visible tiles");
    for gr in sh.groups() {
        sh.set_group(gr);
        assert!(!sh.group_items().iter().any(|it| matches!(it, LItem::Sys(t) if t.app == PApp::Settings)), "nor in any group");
    }
    assert!(!layout_tiles(true, &iyakki_cloudmode::CloudMode::desktop()).iter().any(|t| t.1 == "SETTINGS"), "nor in Settings -> Home layout");
    let r = sh.settings_rect().expect("a Settings icon");
    click_at(&mut sh, &mut g, r);
    assert_eq!(sh.screen_name(), "app:settings", "a click opens Settings");
    key(&mut sh, Key::Esc);
    assert_eq!(sh.screen_name(), "launcher");
    // the keyboard: the key s, F7 (the clock) and the IYAKKI menu (F10 then s) all work too
    key(&mut sh, Key::Char('s'));
    assert_eq!(sh.screen_name(), "app:settings");
    key(&mut sh, Key::Esc);
    key(&mut sh, Key::F(10));
    key(&mut sh, Key::Char('s'));
    assert_eq!(sh.screen_name(), "app:settings");
    key(&mut sh, Key::Esc);
    key(&mut sh, Key::F(7));
    assert_eq!(sh.screen_name(), "app:settings");
    // the launcher, the number keys and the search paths still reach the other apps
    key(&mut sh, Key::Esc);
    open_nth(&mut sh, 1);
    assert_eq!(sh.screen_name(), "app:chat");
    assert!(sh.open_for_demo("settings"), "the chat agent and the IDE open it by name");
}

#[test]
fn the_settings_icon_has_the_permissions_of_the_tile() {
    let (mut sh, mut g) = signed("vb-guest", ("gus", "guestpass1"));
    assert!(!sh.session.as_ref().unwrap().policy.allows_app(PApp::Settings));
    let r = sh.settings_rect().expect("the icon is shown, dimmed");
    click_at(&mut sh, &mut g, r);
    assert_eq!(sh.screen_name(), "launcher", "a guest stays on the home screen");
    assert!(sh.toast_text().is_some_and(|t| t.contains("can't open SETTINGS")), "{:?}", sh.toast_text());
    key(&mut sh, Key::Char('s'));
    assert_eq!(sh.screen_name(), "launcher");
    let audit = std::fs::read_to_string(sh.env.audit.path_buf()).unwrap_or_default();
    assert!(audit.contains("app.denied"), "the refusal is audited like the tile's");
}

#[test]
fn the_speaker_shows_muted_low_medium_high_and_no_output() {
    let (mut sh, mut g) = signed("vb-states", ("root", "rootpass12"));
    for (pct, muted, want) in [(0, false, Speaker::Muted), (20, true, Speaker::Muted), (1, false, Speaker::Low), (33, false, Speaker::Low), (34, false, Speaker::Medium), (66, false, Speaker::Medium), (67, false, Speaker::High), (100, false, Speaker::High)] {
        set_vol(&sh, pct, muted);
        assert_eq!(sh.speaker_state(), want, "{pct}% muted={muted}");
        sh.render(&mut g);
    }
    sh.fnk.sound_probe = Some(false);
    assert_eq!(sh.speaker_state(), Speaker::NoOutput);
    // each state draws a different picture
    let mut pics = Vec::new();
    for st in [Speaker::NoOutput, Speaker::Muted, Speaker::Low, Speaker::Medium, Speaker::High] {
        let mut gi = Gfx::new(64, 64);
        gi.clear(rgb(0, 0, 0));
        gi.icon(st.icon(), 32.0, 32.0, 48.0, rgb(255, 255, 255));
        pics.push(gi.pm_mut().data().to_vec());
    }
    for i in 0..pics.len() {
        for j in i + 1..pics.len() {
            assert_ne!(pics[i], pics[j], "states {i} and {j} look different");
        }
    }
    // the tip says the percent, or why there is no sound
    let s = SoundSettings { volume_pct: 40, ..Default::default() };
    assert_eq!(Speaker::Medium.tip(&s)[0].0, "Volume 40%");
    assert!(Speaker::Muted.tip(&s)[0].0.contains("Muted") && Speaker::Muted.tip(&s)[0].0.contains("40%"));
    assert_eq!(Speaker::NoOutput.tip(&s)[0].0, "No sound output");
}

use iyakki_shared::audioout::SoundSettings;

#[test]
fn a_click_opens_the_dropdown_and_its_mute_button_mutes_keeping_the_level_like_the_mute_key() {
    let (mut sh, mut g) = signed("vb-click", ("root", "rootpass12"));
    set_vol(&sh, 60, false);
    let r = icon(&sh);
    click_at(&mut sh, &mut g, r);
    assert!(sh.volume_slider_open(), "a plain click opens the dropdown");
    assert_eq!(vol(&sh), (60, false), "and changes nothing by itself");
    let mute = sh.hits().iter().rev().find(|h| h.label == "volume mute").expect("a Mute button").rect;
    click_at(&mut sh, &mut g, mute);
    assert_eq!(vol(&sh), (60, true), "muted, the level kept");
    assert_eq!(sh.speaker_state(), Speaker::Muted);
    assert!(sh.volume_slider_open(), "the dropdown stays open for the next change");
    let o = sh.fnk.osd.clone().expect("the same bar the keys show");
    assert_eq!((o.kind, o.muted), (OsdKind::Volume, true));
    let unmute = sh.hits().iter().rev().find(|h| h.label == "volume mute").expect("the same button, now Unmute").rect;
    click_at(&mut sh, &mut g, unmute);
    assert_eq!(vol(&sh), (60, false), "unmuted at the same level");
    // the same result as the mute key
    sh.handle(&Event::Tick);
    sh.handle(&Event::Tick);
    sh.handle(&Event::Fn(crate::fnkeys::FnKey::VolumeMute, true));
    assert_eq!(vol(&sh), (60, true));
    sh.handle(&Event::Fn(crate::fnkeys::FnKey::VolumeMute, false));
    // clicking the icon again closes the dropdown (and does not open it again)
    click_at(&mut sh, &mut g, r);
    assert!(!sh.volume_slider_open(), "a second click on the icon closes it");
    assert_eq!(sh.screen_name(), "launcher");
}

#[test]
fn the_dropdown_has_louder_and_quieter_buttons_in_5_percent_steps_and_esc_closes_it() {
    let (mut sh, mut g) = signed("vb-buttons", ("root", "rootpass12"));
    set_vol(&sh, 50, false);
    let r = icon(&sh);
    click_at(&mut sh, &mut g, r);
    assert!(sh.volume_slider_open());
    sh.render(&mut g);
    for name in ["volume louder", "volume quieter", "volume mute"] {
        assert!(sh.hits().iter().any(|h| h.label == name), "{name} is on screen");
    }
    let up = sh.hits().iter().rev().find(|h| h.label == "volume louder").unwrap().rect;
    click_at(&mut sh, &mut g, up);
    click_at(&mut sh, &mut g, up);
    assert_eq!(vol(&sh), (60, false), "two clicks on Louder: 5 % each");
    let down = sh.hits().iter().rev().find(|h| h.label == "volume quieter").unwrap().rect;
    click_at(&mut sh, &mut g, down);
    assert_eq!(vol(&sh), (55, false));
    // the buttons are inside the panel and do not overlap each other
    let (panel, _) = pop_rects(r, sh.size.0, scale_for(sh.size.0, sh.size.1), 0);
    let btns: Vec<R> = ["volume louder", "volume quieter", "volume mute"].iter().map(|n| sh.hits().iter().rev().find(|h| &h.label == n).unwrap().rect).collect();
    for b in &btns {
        assert!(b.x >= panel.x && b.x + b.w <= panel.x + panel.w && b.y >= panel.y && b.y + b.h <= panel.y + panel.h, "{b:?} inside {panel:?}");
    }
    assert!(btns[0].y + btns[0].h <= btns[1].y && btns[1].y + btns[1].h <= btns[2].y, "stacked without overlap");
    key(&mut sh, Key::Esc);
    assert!(!sh.volume_slider_open());
    assert_eq!(vol(&sh), (55, false));
}

#[test]
fn the_wheel_over_the_speaker_changes_the_one_master_volume_in_5_percent_steps() {
    let (mut sh, mut g) = signed("vb-wheel", ("root", "rootpass12"));
    set_vol(&sh, 50, false);
    let (x, y) = centre(icon(&sh));
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::Scroll(1));
    assert_eq!(vol(&sh), (55, false), "up is louder");
    sh.handle(&Event::Scroll(-1));
    sh.handle(&Event::Scroll(-1));
    assert_eq!(vol(&sh), (45, false));
    sh.handle(&Event::Scroll(2));
    assert_eq!(vol(&sh), (55, false), "two notches, two steps");
    // a step also unmutes, like the keys
    set_vol(&sh, 55, true);
    sh.handle(&Event::Scroll(1));
    assert_eq!(vol(&sh), (60, false));
    let o = sh.fnk.osd.clone().expect("the bar shows");
    assert_eq!((o.kind, o.text.as_str()), (OsdKind::Volume, "60%"));
    // limits
    set_vol(&sh, 98, false);
    sh.handle(&Event::Scroll(3));
    assert_eq!(vol(&sh).0, 100);
    set_vol(&sh, 3, false);
    sh.handle(&Event::Scroll(-3));
    assert_eq!(vol(&sh).0, 0);
    // away from the icon the wheel still turns the pages and leaves the volume alone
    set_vol(&sh, 50, false);
    sh.handle(&Event::MouseMove(640, 400));
    sh.render(&mut g);
    sh.handle(&Event::Scroll(1));
    assert_eq!(vol(&sh), (50, false));
    // the keys move the same value from where the wheel left it
    sh.handle(&Event::Tick);
    sh.handle(&Event::Tick);
    sh.handle(&Event::Fn(crate::fnkeys::FnKey::VolumeUp, true));
    assert_eq!(vol(&sh).0, 55);
    assert_eq!(sh.env.sound_settings().volume_pct, 55, "there is one volume");
}

#[test]
fn dragging_from_the_speaker_sets_the_volume_along_the_slider() {
    let (mut sh, mut g) = signed("vb-drag", ("root", "rootpass12"));
    set_vol(&sh, 30, false);
    let r = icon(&sh);
    let (w, h) = sh.size;
    let s = scale_for(w, h);
    let (_, track) = pop_rects(r, w, s, 0);
    let (x, y) = centre(r);
    sh.render(&mut g);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    assert_eq!(vol(&sh), (30, false), "pressing alone changes nothing");
    // down to the middle of the slider
    let mid = (track.y + track.h / 2.0) as i32;
    sh.handle(&Event::MouseMove(x, mid));
    assert!(sh.volume_slider_open(), "moving with the button down shows the slider");
    let want = pct_at(track, mid as f32);
    assert_eq!(vol(&sh), (want, false));
    assert!((45..=55).contains(&want), "the middle is about half: {want}");
    // and to the top: 100, to below the bottom: 0
    sh.handle(&Event::MouseMove(x, track.y as i32 - 30));
    assert_eq!(vol(&sh).0, 100);
    sh.handle(&Event::MouseMove(x, (track.y + track.h) as i32 + 30));
    assert_eq!(vol(&sh).0, 0);
    sh.handle(&Event::MouseMove(x, (track.y + track.h * 0.25) as i32));
    let q = vol(&sh).0;
    assert!((70..=80).contains(&q), "a quarter from the top is about 75: {q}");
    sh.handle(&Event::MouseUp(x, mid));
    assert!(!sh.volume_slider_open(), "the slider goes when the button is let go");
    assert_eq!(vol(&sh), (q, false), "and the volume stays; the drag was not a click");
    assert!(sh.fnk.osd.as_ref().is_some_and(|o| o.kind == OsdKind::Volume));
}

#[test]
fn holding_the_speaker_shows_the_slider_and_clicking_in_it_sets_the_volume() {
    let (mut sh, mut g) = signed("vb-hold", ("root", "rootpass12"));
    set_vol(&sh, 40, false);
    let r = icon(&sh);
    let (x, y) = centre(r);
    sh.render(&mut g);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    for _ in 0..12 {
        sh.handle(&Event::Tick);
    }
    assert!(sh.volume_slider_open(), "held for a third of a second");
    sh.render(&mut g);
    assert!(sh.hits().iter().any(|h| h.label == "volume slider"));
    sh.handle(&Event::MouseUp(x, y));
    assert_eq!(vol(&sh), (40, false), "holding is not a click: nothing was muted");
    // a quick click opens the dropdown and changes nothing
    click_at(&mut sh, &mut g, r);
    assert!(sh.volume_slider_open());
    assert_eq!(vol(&sh), (40, false));
}

#[test]
fn the_keyboard_opens_the_slider_with_v_and_changes_mutes_and_closes_it() {
    let (mut sh, mut g) = signed("vb-kbd", ("root", "rootpass12"));
    set_vol(&sh, 50, false);
    key(&mut sh, Key::Char('v'));
    assert!(sh.volume_slider_open());
    sh.render(&mut g);
    key(&mut sh, Key::Up);
    assert_eq!(vol(&sh), (55, false));
    key(&mut sh, Key::Down);
    key(&mut sh, Key::Down);
    assert_eq!(vol(&sh), (45, false));
    key(&mut sh, Key::Char('+'));
    key(&mut sh, Key::Char('-'));
    key(&mut sh, Key::Char('-'));
    assert_eq!(vol(&sh).0, 40);
    key(&mut sh, Key::Char('m'));
    assert_eq!(vol(&sh), (40, true), "m mutes here, it does not move a tile");
    key(&mut sh, Key::Enter);
    assert_eq!(vol(&sh), (40, false), "Enter unmutes");
    key(&mut sh, Key::End);
    assert_eq!(vol(&sh).0, 100);
    key(&mut sh, Key::Home);
    assert_eq!(vol(&sh).0, 0);
    key(&mut sh, Key::Esc);
    assert!(!sh.volume_slider_open());
    assert_eq!(sh.screen_name(), "launcher", "Esc closed the slider, it did not sign out");
    assert!(sh.session.is_some());
    // v again opens and closes
    key(&mut sh, Key::Char('v'));
    key(&mut sh, Key::Char('v'));
    assert!(!sh.volume_slider_open());
    // a click elsewhere closes it and still acts: here, opening the Settings icon's app
    key(&mut sh, Key::Char('v'));
    sh.render(&mut g);
    let sr = sh.settings_rect().unwrap();
    click_at(&mut sh, &mut g, sr);
    assert!(!sh.volume_slider_open());
    assert_eq!(sh.screen_name(), "app:settings");
}

#[test]
fn with_no_sound_output_the_speaker_is_crossed_and_says_why_and_the_volume_stays() {
    let (mut sh, mut g) = signed("vb-none", ("root", "rootpass12"));
    set_vol(&sh, 50, false);
    sh.fnk.sound_probe = Some(false);
    sh.render(&mut g);
    assert_eq!(sh.speaker_state(), Speaker::NoOutput);
    let r = icon(&sh);
    click_at(&mut sh, &mut g, r);
    assert_eq!(vol(&sh), (50, false), "nothing is muted");
    let o = sh.fnk.osd.clone().expect("a notice");
    assert_eq!((o.kind, o.text.as_str()), (OsdKind::Notice, "No sound output"));
    sh.fnk.osd = None;
    let (x, y) = centre(r);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::Scroll(1));
    assert_eq!(vol(&sh), (50, false), "the wheel too");
    assert_eq!(sh.fnk.osd.as_ref().map(|o| o.text.as_str()), Some("No sound output"));
    key(&mut sh, Key::Char('v'));
    assert!(!sh.volume_slider_open(), "no slider for nothing to change");
    // hovering draws the reason
    sh.handle(&Event::MouseMove(x, y));
    sh.render(&mut g);
}

#[test]
fn the_volume_in_the_devices_popover_and_settings_follow_the_speaker() {
    let (mut sh, mut g) = signed("vb-one", ("root", "rootpass12"));
    set_vol(&sh, 50, false);
    let (x, y) = centre(icon(&sh));
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::Scroll(1));
    // one value: the services' master, what Settings -> Sound reads and what the Devices popover shows
    assert_eq!(sh.env.services.real().master().percent, 55);
    assert_eq!(sh.env.sound_settings().volume_pct, 55);
    let r = icon(&sh);
    click_at(&mut sh, &mut g, r);
    let mute = sh.hits().iter().rev().find(|h| h.label == "volume mute").expect("the dropdown's Mute button").rect;
    click_at(&mut sh, &mut g, mute);
    assert!(sh.env.services.real().master().muted && sh.env.sound_settings().muted);
    // the Devices popover reads the same master volume (devpop::sound_volume_view takes it from the settings)
    assert!(sh.devpop.wants_refresh_idle(), "and is told to read again");
}

#[test]
fn the_bar_icons_fit_without_overlap_at_four_screen_sizes_and_for_every_role() {
    for who in [("root", "rootpass12"), ("gus", "guestpass1")] {
        let (mut sh, _) = shell_with_users(&format!("vb-fit-{}", who.0));
        login(&mut sh, who.0, who.1);
        sh.fnk.sound_probe = Some(true);
        for (w, h) in SIZES {
            sh.resize_for_test(w, h);
            let mut g = Gfx::new(w, h);
            sh.render(&mut g);
            let s = scale_for(w, h);
            let slots = sh.bar_slots();
            let rects: Vec<R> = (0..slots.count).map(|i| header_button(w, s, i)).collect();
            assert_eq!(slots.speaker.map(|i| rects[i]), sh.speaker_rect());
            assert_eq!(slots.settings.map(|i| rects[i]), sh.settings_rect());
            for (i, a) in rects.iter().enumerate() {
                assert!(a.x >= 0.0 && a.x + a.w <= w as f32 && a.y >= 0.0 && a.y + a.h <= 90.0 * s, "{who:?} {w}x{h}: icon {i} {a:?} inside the screen");
                assert!(a.w >= 24.0 && a.h >= 24.0, "{w}x{h}: tappable {a:?}");
                assert!(rects[i + 1..].iter().all(|b| a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5), "{who:?} {w}x{h}: icons {i} overlap");
            }
            // the name on the left stays clear of the icons, and so does the clock when it is shown
            let name_w = g.text_width(30.0 * s, "IYAKKI", Face::Bold);
            let leftmost = rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
            assert!(40.0 * s + name_w + 12.0 * s <= leftmost, "{who:?} {w}x{h}: the name {name_w} reaches the icons at {leftmost}");
            if let Some(c) = sh.hits().iter().find(|x| x.label == "clock").map(|x| x.rect) {
                assert!(c.x + c.w <= leftmost, "{who:?} {w}x{h}: the clock {c:?} is left of the icons at {leftmost}");
            }
            // the slider panel is inside the screen, below the icon, and its track is inside the panel
            if let Some(sp) = sh.speaker_rect() {
                let (panel, track) = pop_rects(sp, w, s, 0);
                assert!(panel.x >= 0.0 && panel.x + panel.w <= w as f32 && panel.y > sp.y + sp.h && panel.y + panel.h <= h as f32, "{who:?} {w}x{h}: panel {panel:?}");
                assert!(track.x >= panel.x && track.x + track.w <= panel.x + panel.w && track.y >= panel.y && track.y + track.h <= panel.y + panel.h);
                assert!(track.h > 40.0 * s * 0.6, "a track long enough to drag along");
                assert!(sp.contains(centre(sp).0, centre(sp).1));
                assert_eq!(pct_at(track, track.y + track.h), 0);
                assert_eq!(pct_at(track, track.y), 100);
                // open it and draw: the controls still fit
                sh.vol.open = true;
                sh.vol.kb = true;
                sh.render(&mut g);
                assert!(sh.hits().iter().any(|x| x.label == "volume slider" && x.rect == panel));
                sh.vol.open = false;
                sh.vol.kb = false;
            }
            // every tile of every group still fits the grid below the bar
            for gr in sh.groups() {
                sh.set_group(gr);
                sh.render(&mut g);
            }
        }
    }
}

#[test]
fn cloud_mode_hides_the_speaker_but_keeps_settings() {
    let (mut sh, mut g) = signed("vb-cloud", ("root", "rootpass12"));
    assert!(sh.bar_slots().speaker.is_some());
    let mut c = iyakki_cloudmode::CloudMode::desktop();
    c.fn_keys_off = true;
    sh.set_cloud_for_test(c);
    sh.render(&mut g);
    let slots = sh.bar_slots();
    assert!(slots.speaker.is_none() && slots.settings.is_some(), "{slots:?}");
    key(&mut sh, Key::Char('v'));
    assert!(!sh.volume_slider_open());
}

#[test]
fn the_dropdown_lists_the_playing_sounds_and_each_has_its_own_level_that_is_kept_in_the_sound_settings() {
    let (mut sh, mut g) = signed("vb-sources", ("root", "rootpass12"));
    set_vol(&sh, 50, false);
    let r = icon(&sh);
    click_at(&mut sh, &mut g, r);
    assert!(sh.volume_slider_open());
    // nothing is playing: no list
    sh.render(&mut g);
    assert!(!sh.hits().iter().any(|h| h.label == "sound quieter"), "no sounds, no rows");
    let plain = pop_rects(r, sh.size.0, scale_for(sh.size.0, sh.size.1), 0).0;
    // two sounds are playing (the shell reads them from the mixer; here they are given)
    sh.vol.sources = vec![("radio".to_string(), 100), ("Browser".to_string(), 100)];
    sh.render(&mut g);
    let (panel, _) = pop_rects(r, sh.size.0, scale_for(sh.size.0, sh.size.1), 2);
    assert!(panel.h > plain.h, "the panel grows for the list");
    let downs: Vec<R> = sh.hits().iter().filter(|h| h.label == "sound quieter").map(|h| h.rect).collect();
    let ups: Vec<R> = sh.hits().iter().filter(|h| h.label == "sound louder").map(|h| h.rect).collect();
    assert_eq!((downs.len(), ups.len()), (2, 2));
    for b in downs.iter().chain(ups.iter()) {
        assert!(b.x >= panel.x && b.x + b.w <= panel.x + panel.w && b.y >= panel.y && b.y + b.h <= panel.y + panel.h, "{b:?} inside {panel:?}");
    }
    let level = |sh: &Shell, name: &str| sh.env.sound_settings().source_levels.get(name).copied();
    // Browser (the second row) quieter twice: 80; the radio is left alone; the master volume is untouched
    let second = sh.hits().iter().filter(|h| h.label == "sound quieter").nth(1).unwrap().rect;
    click_at(&mut sh, &mut g, second);
    sh.render(&mut g);
    let second = sh.hits().iter().filter(|h| h.label == "sound quieter").nth(1).unwrap().rect;
    click_at(&mut sh, &mut g, second);
    assert_eq!(level(&sh, "Browser"), Some(80));
    assert_eq!(level(&sh, "radio"), None);
    assert_eq!(vol(&sh), (50, false), "the master volume did not move");
    assert!(sh.volume_slider_open(), "the dropdown stays open");
    // louder to the full level removes the setting; never above 100
    sh.render(&mut g);
    for _ in 0..4 {
        sh.render(&mut g);
        let up = sh.hits().iter().filter(|h| h.label == "sound louder").nth(1).unwrap().rect;
        click_at(&mut sh, &mut g, up);
    }
    assert_eq!(level(&sh, "Browser"), None, "100 is kept as no setting");
}

#[test]
fn the_bar_does_not_move_after_sign_in_the_voice_sign_has_its_place_on_the_first_frame() {
    // KI-35302: the voice sign used to appear a few heartbeats after sign-in and push the speaker aside; a tap in those beats could hit the sign
    let (mut sh, _) = shell_with_users("volbar-first-frame");
    login(&mut sh, "root", "rootpass12");
    sh.fnk.sound_probe = Some(true);
    let mut g = Gfx::new(1280, 720);
    // the first frame: the beat that signs the person in; no settling heartbeat for the voice policy has run after it
    let mut beats = 0;
    while sh.session.is_none() && beats < 5 {
        sh.handle(&Event::Tick);
        beats += 1;
    }
    sh.render(&mut g);
    assert!(sh.session.is_some(), "signed in");
    let first = sh.bar_order_with(false);
    let first_slots = sh.bar_slots();
    assert!(first.contains(&BarButton::GemVoice), "the voice sign is in the bar from the first frame while voice is allowed: {first:?}");
    for _ in 0..3 {
        sh.handle(&Event::Tick);
        sh.render(&mut g);
        assert_eq!(sh.bar_order_with(false), first, "the bar keeps its order on every beat after sign-in");
    }
    let (a, b) = (sh.bar_slots(), first_slots);
    assert_eq!((a.speaker, a.settings, a.count), (b.speaker, b.settings, b.count), "the speaker and Settings keep their slots");
}
